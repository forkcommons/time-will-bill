//! OpenTelemetry traces and OTLP metrics, for the office's own collector only.
//!
//! Off by default: nothing is recorded or exported unless the office set both the OTLP address
//! and its token. The old program read these from `OTEL_EXPORTER_OTLP_*`; here they are office
//! settings. Exports go to `{base}/v1/traces` and `{base}/v1/metrics` with
//! `Content-Type: application/json` (see tools/services/opentelemetry/SOURCE.md).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};
use std::time::Duration;

use rusqlite::params;
use serde_json::{Map, Value, json};
use twb_core::http::Request;
use twb_core::{App, Error, Instant, Reader, Result};

use crate::metrics::{self, Labels};
use crate::rules;
use crate::store;

tokio::task_local! {
    static CURRENT_TRACE: (String, String);
}

/// Remembered for the reply header, which must be quick and cannot wait for a query. Kept by
/// database, so that two programs in one process (tests) do not share it.
static TRACING_ON: LazyLock<RwLock<HashMap<PathBuf, bool>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Remembers whether tracing is on for a database.
pub fn set_tracing_cached_for(key: &Path, on: bool) {
    TRACING_ON
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key.to_path_buf(), on);
}

/// Remembers whether tracing is on for the program of this app.
pub fn set_tracing_cached(app: &App, on: bool) {
    set_tracing_cached_for(app.database_path(), on);
}

/// True when tracing was on at the last check for the program of this app.
pub fn tracing_cached(app: &App) -> bool {
    TRACING_ON
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(app.database_path())
        .copied()
        .unwrap_or(false)
}

/// Reads whether tracing is on and remembers it for the reply header.
pub async fn refresh_tracing_cache(app: &App) -> Result<bool> {
    let on = app.read(is_otel_tracing_active).await?;
    set_tracing_cached(app, on);
    Ok(on)
}

/// The `traceparent` header of a reply when tracing is on, else nothing. It is made without a
/// query so the reply does not wait.
pub fn reply_traceparent_headers(app: &App) -> Vec<(String, String)> {
    if !tracing_cached(app) {
        return Vec::new();
    }
    let trace_id = store::random_hex(16);
    let span_id = store::random_hex(8);
    vec![(
        "traceparent".to_owned(),
        format!("00-{trace_id}-{span_id}-01"),
    )]
}

/// The auth headers of the collector.
pub type HeaderList = Vec<(String, String)>;
/// The base address of the collector and its auth headers.
pub type OtlpConnection = (String, HeaderList);
type HistogramRow = (Labels, Vec<i64>, Vec<f64>, i64, f64);
type SpanRow = (
    i64,
    String,
    String,
    Option<String>,
    String,
    Instant,
    Instant,
    String,
);

pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `_deployment_environment`: the deployment name, else `production`.
pub fn deployment_environment(r: &Reader) -> Result<String> {
    let value: String = r.setting("deployment_env")?;
    let value = value.trim();
    Ok(if value.is_empty() {
        "production".to_owned()
    } else {
        value.to_owned()
    })
}

/// `_metric_attrs`: `{"environment": <deployment>}`.
pub fn metric_attrs(r: &Reader) -> Result<BTreeMap<String, String>> {
    Ok(BTreeMap::from([(
        "environment".to_owned(),
        deployment_environment(r)?,
    )]))
}

/// `resolve_otlp_connection`: the collector base address and its auth headers, when both the
/// address and the token are set.
pub fn resolve_otlp_connection(r: &Reader) -> Result<Option<OtlpConnection>> {
    let endpoint_raw: String = r.setting("otel_exporter_otlp_endpoint")?;
    let token = r.secret_setting("otel_exporter_otlp_token")?;
    let endpoint = endpoint_raw.trim();
    let token = token.trim();
    if endpoint.is_empty() || token.is_empty() {
        return Ok(None);
    }
    let base = rules::normalize_otlp_base(endpoint);
    if base.is_empty() {
        return Ok(None);
    }
    let auth = rules::build_otlp_auth_header(token);
    Ok(Some((base, vec![("Authorization".to_owned(), auth)])))
}

/// `_export_allowed`: true when the office set an OTLP address and token.
pub fn export_allowed(r: &Reader) -> Result<bool> {
    Ok(resolve_otlp_connection(r)?.is_some())
}

/// `is_otel_tracing_active`: tracing is on and the collector is set.
pub fn is_otel_tracing_active(r: &Reader) -> Result<bool> {
    Ok(r.setting::<bool>("enable_tracing")? && export_allowed(r)?)
}

/// `is_otel_metrics_active`: metrics are on and the collector is set.
pub fn is_otel_metrics_active(r: &Reader) -> Result<bool> {
    Ok(r.setting::<bool>("enable_metrics")? && export_allowed(r)?)
}

/// `trace_user_attrs`: a user id goes on spans only after an explicit detailed-analytics opt-in.
/// The new program has no usage statistics, so this is always empty (and never on metrics).
pub fn trace_user_attrs(_user_id: Option<i64>) -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// `install_id_attr`: the random id of this installation, set once.
pub async fn install_id_attr(app: &App) -> Result<BTreeMap<String, String>> {
    let id = app.write(|tx| store::ensure_install_id(tx)).await?;
    Ok(BTreeMap::from([("install_id".to_owned(), id)]))
}

pub(crate) fn install_id_attr_tx(r: &Reader) -> Result<BTreeMap<String, String>> {
    let id = store::ensure_install_id(r)?;
    Ok(BTreeMap::from([("install_id".to_owned(), id)]))
}

/// `_flatten_attrs`: strings, numbers and booleans stay; other values become text.
pub fn flatten_attrs(attrs: &Map<String, Value>) -> BTreeMap<String, Value> {
    rules::flatten_attrs(attrs)
}

/// `get_trace_context_for_logs`: the hex ids of the span in hand, or empty outside a span.
pub fn get_trace_context_for_logs() -> BTreeMap<String, String> {
    CURRENT_TRACE
        .try_with(|(trace_id, span_id)| {
            BTreeMap::from([
                ("trace_id".to_owned(), trace_id.clone()),
                ("span_id".to_owned(), span_id.clone()),
            ])
        })
        .unwrap_or_default()
}

/// `inject_traceparent_headers`: adds the W3C traceparent of the span in hand, if there is one.
pub fn inject_traceparent_headers(headers: &mut Vec<(String, String)>) {
    headers.extend(traceparent_headers());
}

pub fn traceparent_headers() -> Vec<(String, String)> {
    CURRENT_TRACE
        .try_with(|(trace_id, span_id)| {
            vec![(
                "traceparent".to_owned(),
                format!("00-{trace_id}-{span_id}-01"),
            )]
        })
        .unwrap_or_default()
}

fn new_attribute(key: &str, value: Value) -> Value {
    let any = match value {
        Value::String(text) => json!({"stringValue": text}),
        Value::Bool(flag) => json!({"boolValue": flag}),
        Value::Number(number) => match number.as_i64() {
            Some(whole) => json!({"intValue": whole.to_string()}),
            None => json!({"doubleValue": number.as_f64().unwrap_or(0.0)}),
        },
        other => json!({"stringValue": other.to_string()}),
    };
    json!({"key": key, "value": any})
}

fn attributes_from_map(attrs: &Map<String, Value>) -> Vec<Value> {
    attrs
        .iter()
        .map(|(key, value)| new_attribute(key, value.clone()))
        .collect()
}

fn attributes_from_labels(labels: &Labels) -> Vec<Value> {
    labels
        .iter()
        .map(|(key, value)| new_attribute(key, Value::String(value.clone())))
        .collect()
}

fn resource_attributes(r: &Reader) -> Result<Vec<Value>> {
    Ok(vec![
        new_attribute("service.name", Value::String("timetracker".to_owned())),
        new_attribute("service.version", Value::String(app_version().to_owned())),
        new_attribute(
            "deployment.environment",
            Value::String(deployment_environment(r)?),
        ),
    ])
}

fn resource(r: &Reader) -> Result<Value> {
    Ok(json!({"attributes": resource_attributes(r)?}))
}

fn nanos(at: Instant) -> String {
    (i128::from(at.unix()) * 1_000_000_000).to_string()
}

/// `business_span`: runs a closure inside a child span with `install_id` and the flattened
/// attributes; `user_id` never goes on a span without the detailed-analytics opt-in.
pub async fn business_span<T, F, Fut>(
    app: &App,
    name: &str,
    user_id: Option<i64>,
    attributes: Map<String, Value>,
    f: F,
) -> Result<T>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let active = app.read(is_otel_tracing_active).await?;
    if !active {
        return f().await;
    }
    let parent = CURRENT_TRACE
        .try_with(|(trace_id, span_id)| (trace_id.clone(), Some(span_id.clone())))
        .ok();
    let (trace_id, parent_id) = match parent {
        Some((trace_id, parent)) => (trace_id, parent),
        None => (store::random_hex(16), None),
    };
    let span_id = store::random_hex(8);
    let flat = flatten_attrs(&attributes);
    let id = app
        .write({
            let trace_id = trace_id.clone();
            let span_id = span_id.clone();
            let parent_id = parent_id.clone();
            let name = name.to_owned();
            let flat = flat.clone();
            move |tx| {
                let mut merged = Map::new();
                for (key, value) in install_id_attr_tx(tx)? {
                    merged.insert(key, Value::String(value));
                }
                for (key, value) in flat {
                    merged.insert(key, value);
                }
                for (key, value) in trace_user_attrs(user_id) {
                    merged.insert(key, Value::String(value));
                }
                let now = tx.now();
                tx.execute(
                    "INSERT INTO monitoring_spans
                     (trace_id, span_id, parent_span_id, name, start_time, end_time, attributes)
                     VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
                    params![
                        trace_id,
                        span_id,
                        parent_id,
                        name,
                        now,
                        Value::Object(merged).to_string()
                    ],
                )?;
                Ok(tx.last_insert_rowid())
            }
        })
        .await?;
    let result = CURRENT_TRACE.scope((trace_id, span_id), f()).await;
    let end = app.now();
    app.write(move |tx| {
        tx.execute(
            "UPDATE monitoring_spans SET end_time = ?1 WHERE id = ?2",
            params![end, id],
        )?;
        Ok(())
    })
    .await?;
    result
}

// ---------------------------------------------------------------- OpenTelemetry metric recording

fn active_metrics(r: &Reader) -> Result<Option<String>> {
    if !is_otel_metrics_active(r)? {
        return Ok(None);
    }
    Ok(Some(deployment_environment(r)?))
}

fn otel_labels(environment: &str, pairs: &[(&str, &str)]) -> Labels {
    let mut out = BTreeMap::new();
    out.insert("environment".to_owned(), environment.to_owned());
    for (key, value) in pairs {
        out.insert((*key).to_owned(), (*value).to_owned());
    }
    out
}

/// `record_http_server_metrics`: the `http.server.*` metrics of the old program.
pub async fn record_http_server_metrics(
    app: &App,
    method: &str,
    route: &str,
    status_code: u16,
    duration_s: f64,
) -> Result<()> {
    let (method, route) = (method.to_owned(), route.to_owned());
    app.write(move |tx| record_http_server_metrics_tx(tx, &method, &route, status_code, duration_s))
        .await
}

pub(crate) fn record_http_server_metrics_tx(
    r: &Reader,
    method: &str,
    route: &str,
    status_code: u16,
    duration_s: f64,
) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    let now = r.now();
    let method_attr = if method.trim().is_empty() {
        "UNKNOWN"
    } else {
        method.trim()
    };
    let class = rules::status_class(status_code);
    // The histogram keeps method and status class only (no route: high cardinality).
    metrics::observe_histogram(
        r,
        now,
        "http.server.duration",
        &otel_labels(
            &environment,
            &[("http.method", method_attr), ("status_class", class)],
        ),
        rules::HTTP_DURATION_BOUNDARIES,
        duration_s,
    )?;
    // The counter keeps the route for traffic volume.
    let route_attr = if route.trim().is_empty() {
        "unknown"
    } else {
        route.trim()
    };
    metrics::add_counter(
        r,
        now,
        "http.server.requests",
        &otel_labels(
            &environment,
            &[
                ("http.method", method_attr),
                ("http.route", route_attr),
                ("status_class", class),
            ],
        ),
        1,
    )?;
    if status_code >= 400 {
        metrics::add_counter(
            r,
            now,
            "http.server.errors",
            &otel_labels(
                &environment,
                &[("http.method", method_attr), ("status_class", class)],
            ),
            1,
        )?;
    }
    Ok(())
}

/// `record_invoice_created`.
pub async fn record_invoice_created(app: &App) -> Result<()> {
    app.write(|tx| record_invoice_created_tx(tx)).await
}

pub(crate) fn record_invoice_created_tx(r: &Reader) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    metrics::add_counter(
        r,
        r.now(),
        "timetracker.invoice.created",
        &otel_labels(&environment, &[]),
        1,
    )
}

/// `record_invoice_duration_seconds`: operation is `pdf` or `create`.
pub async fn record_invoice_duration_seconds(
    app: &App,
    seconds: f64,
    operation: &str,
) -> Result<()> {
    let operation = operation.to_owned();
    app.write(move |tx| record_invoice_duration_seconds_tx(tx, seconds, &operation))
        .await
}

pub(crate) fn record_invoice_duration_seconds_tx(
    r: &Reader,
    seconds: f64,
    operation: &str,
) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    metrics::observe_histogram(
        r,
        r.now(),
        "timetracker.invoice.duration",
        &otel_labels(&environment, &[("operation", operation)]),
        &[],
        seconds,
    )
}

/// `record_report_generated`.
pub async fn record_report_generated(app: &App) -> Result<()> {
    app.write(|tx| record_report_generated_tx(tx)).await
}

pub(crate) fn record_report_generated_tx(r: &Reader) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    metrics::add_counter(
        r,
        r.now(),
        "timetracker.report.generated",
        &otel_labels(&environment, &[]),
        1,
    )
}

/// `record_export_duration_seconds`: export_kind is csv, excel or pdf.
pub async fn record_export_duration_seconds(
    app: &App,
    seconds: f64,
    export_kind: &str,
) -> Result<()> {
    let export_kind = export_kind.to_owned();
    app.write(move |tx| record_export_duration_seconds_tx(tx, seconds, &export_kind))
        .await
}

pub(crate) fn record_export_duration_seconds_tx(
    r: &Reader,
    seconds: f64,
    export_kind: &str,
) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    metrics::observe_histogram(
        r,
        r.now(),
        "timetracker.export.duration",
        &otel_labels(&environment, &[("export_kind", export_kind)]),
        &[],
        seconds,
    )
}

/// `record_background_job_outcome`.
pub async fn record_background_job_outcome(app: &App, job_id: &str, success: bool) -> Result<()> {
    let job_id = job_id.to_owned();
    app.write(move |tx| record_background_job_outcome_tx(tx, &job_id, success))
        .await
}

pub(crate) fn record_background_job_outcome_tx(
    r: &Reader,
    job_id: &str,
    success: bool,
) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    let label = rules::safe_job_id(Some(job_id));
    let name = if success {
        "background_job.success"
    } else {
        "background_job.failure"
    };
    metrics::add_counter(
        r,
        r.now(),
        name,
        &otel_labels(&environment, &[("job_id", &label)]),
        1,
    )
}

/// `record_webhook_delivery`.
pub async fn record_webhook_delivery(app: &App, event_type: &str, success: bool) -> Result<()> {
    let event_type = event_type.to_owned();
    app.write(move |tx| record_webhook_delivery_tx(tx, &event_type, success))
        .await
}

pub(crate) fn record_webhook_delivery_tx(
    r: &Reader,
    event_type: &str,
    success: bool,
) -> Result<()> {
    let Some(environment) = active_metrics(r)? else {
        return Ok(());
    };
    let label = rules::truncate_chars(event_type.trim(), 128);
    let label = if label.is_empty() {
        "unknown".to_owned()
    } else {
        label
    };
    let name = if success {
        "webhook.delivery.success"
    } else {
        "webhook.delivery.failure"
    };
    metrics::add_counter(
        r,
        r.now(),
        name,
        &otel_labels(&environment, &[("event_type", &label)]),
        1,
    )
}

// ---------------------------------------------------------------- OTLP export

const COUNTERS: &[(&str, &str, &str)] = &[
    ("http.server.requests", "1", "HTTP server request count"),
    (
        "http.server.errors",
        "1",
        "HTTP server responses with 4xx/5xx status",
    ),
    ("timetracker.invoice.created", "1", "Invoices created"),
    ("timetracker.report.generated", "1", "Reports generated"),
    (
        "background_job.success",
        "1",
        "Scheduled job completed successfully",
    ),
    ("background_job.failure", "1", "Scheduled job failed"),
    (
        "webhook.delivery.success",
        "1",
        "Outbound webhook delivery success",
    ),
    (
        "webhook.delivery.failure",
        "1",
        "Outbound webhook delivery failure",
    ),
];

const HISTOGRAMS: &[(&str, &str, &str)] = &[
    (
        "http.server.duration",
        "s",
        "HTTP server request duration in seconds",
    ),
    (
        "timetracker.invoice.duration",
        "s",
        "Invoice-related durations (operation label: pdf | create)",
    ),
    (
        "timetracker.export.duration",
        "s",
        "Export operation duration",
    ),
];

fn counter_definition(name: &str) -> Option<(&'static str, &'static str)> {
    COUNTERS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, unit, description)| (*unit, *description))
}

fn histogram_definition(name: &str) -> Option<(&'static str, &'static str)> {
    HISTOGRAMS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, unit, description)| (*unit, *description))
}

fn build_metrics_request(r: &Reader, now: Instant, started: Instant) -> Result<Value> {
    let mut counters: BTreeMap<String, Vec<(Labels, i64)>> = BTreeMap::new();
    {
        let mut q =
            r.prepare("SELECT name, labels, value FROM monitoring_counters ORDER BY name, labels")?;
        let rows = q
            .query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (name, labels, value) in rows {
            if counter_definition(&name).is_none() {
                continue;
            }
            let labels: Labels = serde_json::from_str(&labels)?;
            counters.entry(name).or_default().push((labels, value));
        }
    }
    let mut histograms: BTreeMap<String, Vec<HistogramRow>> = BTreeMap::new();
    {
        let mut q = r.prepare(
            "SELECT name, labels, buckets, bounds, count, sum FROM monitoring_histograms
             ORDER BY name, labels",
        )?;
        let rows = q
            .query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, String>(2)?,
                    x.get::<_, String>(3)?,
                    x.get::<_, i64>(4)?,
                    x.get::<_, f64>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (name, labels, buckets, bounds, count, sum) in rows {
            if histogram_definition(&name).is_none() {
                continue;
            }
            let labels: Labels = serde_json::from_str(&labels)?;
            let buckets: Vec<i64> = serde_json::from_str(&buckets)?;
            let bounds: Vec<f64> = serde_json::from_str(&bounds)?;
            histograms
                .entry(name)
                .or_default()
                .push((labels, buckets, bounds, count, sum));
        }
    }
    let mut out: Vec<Value> = Vec::new();
    for (name, unit, description) in COUNTERS {
        let Some(points) = counters.get(*name) else {
            continue;
        };
        let data_points: Vec<Value> = points
            .iter()
            .map(|(labels, value)| {
                json!({
                    "attributes": attributes_from_labels(labels),
                    "startTimeUnixNano": nanos(started),
                    "timeUnixNano": nanos(now),
                    "asInt": value.to_string()
                })
            })
            .collect();
        out.push(json!({
            "name": name,
            "unit": unit,
            "description": description,
            "sum": {
                "dataPoints": data_points,
                "aggregationTemporality": 2,
                "isMonotonic": true
            }
        }));
    }
    for (name, unit, description) in HISTOGRAMS {
        let Some(points) = histograms.get(*name) else {
            continue;
        };
        let data_points: Vec<Value> = points
            .iter()
            .map(|(labels, buckets, bounds, count, sum)| {
                let bucket_counts: Vec<String> =
                    buckets.iter().map(|count| count.to_string()).collect();
                json!({
                    "attributes": attributes_from_labels(labels),
                    "startTimeUnixNano": nanos(started),
                    "timeUnixNano": nanos(now),
                    "count": count.to_string(),
                    "sum": sum,
                    "bucketCounts": bucket_counts,
                    "explicitBounds": bounds
                })
            })
            .collect();
        out.push(json!({
            "name": name,
            "unit": unit,
            "description": description,
            "histogram": {
                "dataPoints": data_points,
                "aggregationTemporality": 2
            }
        }));
    }
    // The observable gauge of timetracker.active_timers.
    let environment = deployment_environment(r)?;
    let active = metrics::active_timers_count(r)?;
    out.push(json!({
        "name": "timetracker.active_timers",
        "unit": "1",
        "description": "Count of time entries with no end_time (active timers)",
        "gauge": {
            "dataPoints": [{
                "attributes": attributes_from_labels(&otel_labels(&environment, &[])),
                "timeUnixNano": nanos(now),
                "asInt": active.to_string()
            }]
        }
    }));
    Ok(json!({
        "resourceMetrics": [{
            "resource": resource(r)?,
            "scopeMetrics": [{
                "scope": {"name": "timetracker", "version": app_version()},
                "metrics": out
            }]
        }]
    }))
}

fn build_traces_request(r: &Reader, spans: &[SpanRow]) -> Result<Value> {
    let items: Vec<Value> = spans
        .iter()
        .map(
            |(_, trace_id, span_id, parent, name, start, end, attrs)| -> Result<Value> {
                let parsed: Value = serde_json::from_str(attrs)?;
                let attrs = match parsed {
                    Value::Object(map) => map,
                    _ => {
                        return Err(Error::internal(
                            "a stored span does not hold an attribute object",
                        ));
                    }
                };
                let mut span = json!({
                    "traceId": trace_id,
                    "spanId": span_id,
                    "name": name,
                    "kind": 1,
                    "startTimeUnixNano": nanos(*start),
                    "endTimeUnixNano": nanos(*end),
                    "attributes": attributes_from_map(&attrs)
                });
                if let Some(parent) = parent.as_ref().filter(|p| !p.is_empty())
                    && let Some(object) = span.as_object_mut()
                {
                    object.insert("parentSpanId".to_owned(), Value::String(parent.clone()));
                }
                Ok(span)
            },
        )
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "resourceSpans": [{
            "resource": resource(r)?,
            "scopeSpans": [{
                "scope": {"name": "timetracker.business", "version": app_version()},
                "spans": items
            }]
        }]
    }))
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

async fn hold_for(app: &App, now: Instant, reply: &twb_core::http::Reply) -> Result<bool> {
    let Some(seconds) = retry_after_header(&reply.headers) else {
        return Ok(false);
    };
    let until = now.add_seconds(seconds);
    app.write(move |tx| store::set_state(tx, "otel_retry_after", &until.to_string()))
        .await?;
    Ok(true)
}

async fn clear_hold(app: &App) -> Result<()> {
    app.write(|tx| store::set_state(tx, "otel_retry_after", ""))
        .await
}

/// Sends the counters, histograms and the active-timers gauge to the collector.
/// Returns true when the collector asked us to wait (`Retry-After`).
async fn export_metrics(app: &App, now: Instant) -> Result<bool> {
    let prepared = app
        .write(move |tx| {
            let Some((base, headers)) = resolve_otlp_connection(tx)? else {
                return Ok(None);
            };
            let started = store::ensure_started_at(tx, now)?;
            let body = build_metrics_request(tx, now, started)?;
            let debug = tx.setting::<bool>("otel_debug_logging")?;
            Ok(Some((base, headers, body, debug)))
        })
        .await?;
    let Some((base, headers, body, debug)) = prepared else {
        return Ok(false);
    };
    let url = format!("{}/v1/metrics", base.trim_end_matches('/'));
    if debug {
        let bytes = body.to_string().len();
        tracing::info!("OpenTelemetry metrics: sending {} bytes to {}", bytes, url);
    } else {
        tracing::debug!("OpenTelemetry metrics: sending to {}", url);
    }
    let mut request = Request::post(url).json(&body)?;
    for (name, value) in headers {
        request = request.header(name, value);
    }
    request.timeout = Some(Duration::from_secs(10));
    match send_observed(app, request).await {
        Ok(reply) if (200..300).contains(&reply.status) => {
            app.write(move |tx| {
                store::set_state(tx, "otel_last_metrics_export_at", &now.to_string())
            })
            .await?;
            clear_hold(app).await?;
            Ok(false)
        }
        Ok(reply) => {
            tracing::warn!(
                "OpenTelemetry metrics export returned HTTP {}",
                reply.status
            );
            if retryable(reply.status) {
                let _ = hold_for(app, now, &reply).await?;
                Ok(true)
            } else {
                Ok(false)
            }
        }
        Err(e) => {
            tracing::warn!("OpenTelemetry metrics export failed: {}", e.message);
            Ok(true)
        }
    }
}

/// Sends the business spans that were not sent yet.
async fn export_traces(app: &App, now: Instant) -> Result<bool> {
    let prepared = app
        .write(move |tx| {
            let Some((base, headers)) = resolve_otlp_connection(tx)? else {
                return Ok(None);
            };
            let mut q = tx.prepare(
                "SELECT id, trace_id, span_id, parent_span_id, name, start_time, end_time, attributes
                 FROM monitoring_spans
                 WHERE end_time IS NOT NULL AND exported_at IS NULL AND given_up_at IS NULL
                 ORDER BY id LIMIT 500",
            )?;
            let rows = q
                .query_map([], |x| {
                    Ok((
                        x.get::<_, i64>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, String>(2)?,
                        x.get::<_, Option<String>>(3)?,
                        x.get::<_, String>(4)?,
                        x.get::<_, String>(5)?,
                        x.get::<_, String>(6)?,
                        x.get::<_, String>(7)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if rows.is_empty() {
                return Ok(None);
            }
            let mut ids = Vec::new();
            let mut spans = Vec::new();
            for row in rows {
                let start = Instant::parse(&row.5)?;
                let end = Instant::parse(&row.6)?;
                ids.push(row.0);
                spans.push((
                    row.0,
                    row.1,
                    row.2,
                    row.3,
                    row.4,
                    start,
                    end,
                    row.7,
                ));
            }
            let body = build_traces_request(tx, &spans)?;
            let debug = tx.setting::<bool>("otel_debug_logging")?;
            Ok(Some((base, headers, body, ids, debug)))
        })
        .await?;
    let Some((base, headers, body, ids, debug)) = prepared else {
        return Ok(false);
    };
    let url = format!("{}/v1/traces", base.trim_end_matches('/'));
    if debug {
        let bytes = body.to_string().len();
        tracing::info!(
            "OpenTelemetry traces: sending {} spans in {} bytes to {}",
            ids.len(),
            bytes,
            url
        );
    } else {
        tracing::debug!(
            "OpenTelemetry traces: sending {} spans to {}",
            ids.len(),
            url
        );
    }
    let mut request = Request::post(url).json(&body)?;
    for (name, value) in headers {
        request = request.header(name, value);
    }
    request.timeout = Some(Duration::from_secs(10));
    match send_observed(app, request).await {
        Ok(reply) if (200..300).contains(&reply.status) => {
            let ids_for_write = ids.clone();
            let stopper = app.clone();
            app.write(move |tx| {
                for id in ids_for_write {
                    if stopper.stopping() {
                        break;
                    }
                    tx.execute(
                        "UPDATE monitoring_spans SET exported_at = ?1 WHERE id = ?2",
                        params![now, id],
                    )?;
                }
                store::set_state(tx, "otel_last_traces_export_at", &now.to_string())
            })
            .await?;
            clear_hold(app).await?;
            Ok(false)
        }
        Ok(reply) => {
            tracing::warn!("OpenTelemetry traces export returned HTTP {}", reply.status);
            if retryable(reply.status) {
                hold_for(app, now, &reply).await
            } else {
                let ids_for_write = ids.clone();
                let stopper = app.clone();
                app.write(move |tx| {
                    for id in ids_for_write {
                        if stopper.stopping() {
                            break;
                        }
                        tx.execute(
                            "UPDATE monitoring_spans SET given_up_at = ?1 WHERE id = ?2",
                            params![now, id],
                        )?;
                    }
                    Ok(())
                })
                .await?;
                Ok(false)
            }
        }
        Err(e) => {
            tracing::warn!("OpenTelemetry traces export failed: {}", e.message);
            Ok(false)
        }
    }
}

async fn export_all(app: &App, force: bool) -> Result<()> {
    let now = app.now();
    if !force {
        let hold = app
            .read(|r| store::get_state(r, "otel_retry_after"))
            .await?;
        if let Some(until) = hold.as_deref().and_then(|t| Instant::parse(t).ok())
            && now.unix() < until.unix()
        {
            return Ok(());
        }
    }
    let metrics_active = app.read(is_otel_metrics_active).await?;
    if metrics_active && export_metrics(app, now).await? {
        return Ok(());
    }
    let traces_active = app.read(is_otel_tracing_active).await?;
    if traces_active {
        export_traces(app, now).await?;
    }
    Ok(())
}

/// The job calls this: exports when the interval of the office setting has passed.
pub async fn export_if_due(app: &App) -> Result<()> {
    let (tracing, active) = app
        .read(|r| {
            let tracing = is_otel_tracing_active(r)?;
            let active = tracing || is_otel_metrics_active(r)?;
            Ok((tracing, active))
        })
        .await?;
    set_tracing_cached(app, tracing);
    if !active {
        return Ok(());
    }
    let now = app.now();
    let interval_ms: i64 = app
        .read(|r| r.setting("otel_metrics_export_interval_ms"))
        .await?;
    let last = app
        .read(|r| store::get_state(r, "otel_last_attempt_at"))
        .await?
        .and_then(|text| Instant::parse(&text).ok());
    let due = match last {
        None => true,
        Some(last) => now.seconds_since(last).max(0) * 1000 >= interval_ms,
    };
    if !due {
        return Ok(());
    }
    app.write(move |tx| store::set_state(tx, "otel_last_attempt_at", &now.to_string()))
        .await?;
    export_all(app, false).await
}

/// `force_flush`: exports now, whatever the interval says.
pub async fn flush(app: &App) -> Result<()> {
    export_all(app, true).await
}

/// Sends a request. The outside call hook of core records every call of `core::http`.
pub(crate) async fn send_observed(app: &App, request: Request) -> Result<twb_core::http::Reply> {
    app.send(request).await
}
