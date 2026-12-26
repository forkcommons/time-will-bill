//! The doors of monitoring: `/metrics` for Prometheus and the status of the monitoring screen.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::body::Body;
use twb_core::axum::http::{HeaderMap, StatusCode, header};
use twb_core::axum::response::Response;
use twb_core::{Ctx, Dec4, Error, Instant, Json, Query, Result};

use crate::metrics;
use crate::otel;
use crate::sentry;
use crate::store;

#[derive(Debug, Deserialize)]
pub struct MetricsQuery {
    token: Option<String>,
}

fn same_secret(provided: &str, expected: &str) -> bool {
    if provided.is_empty() || provided.len() != expected.len() {
        return false;
    }
    provided
        .as_bytes()
        .iter()
        .zip(expected.as_bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// `GET /metrics`: the Prometheus text. With a `metrics_token` setting, the caller needs
/// `X-Metrics-Token: <key>` or `?token=<key>`. Without the setting it is open, as in the old program.
pub async fn prometheus(
    c: Ctx,
    headers: HeaderMap,
    Query(query): Query<MetricsQuery>,
) -> Result<Response> {
    let started = std::time::Instant::now();
    let expected = c.read(|r| r.secret_setting("metrics_token")).await?;
    let expected = expected.trim();
    if !expected.is_empty() {
        let from_header = headers
            .get("x-metrics-token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim();
        let from_query = query.token.as_deref().unwrap_or("").trim();
        let provided = if !from_header.is_empty() {
            from_header
        } else {
            from_query
        };
        if !same_secret(provided, expected) {
            let elapsed = started.elapsed().as_secs_f64();
            metrics::record_http_request(&c.app, "GET", "/metrics", 401, elapsed).await?;
            return Err(Error::new(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "The metrics key is missing or wrong.",
            ));
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    metrics::record_http_request(&c.app, "GET", "/metrics", 200, elapsed).await?;
    let text = metrics::prometheus(&c.app).await?;
    Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )
        .body(Body::from(text))
        .map_err(Error::internal)
}

#[derive(Debug, Serialize, TS)]
pub struct MonitoringStatus {
    /// The OpenTelemetry address of the office (empty: not set).
    pub otlp_endpoint: String,
    pub otlp_token_set: bool,
    pub otel_configured: bool,
    pub tracing_active: bool,
    pub metrics_active: bool,
    pub export_interval_ms: i64,
    pub deployment_env: String,
    pub otel_debug_logging: bool,
    pub sentry_dsn_set: bool,
    pub sentry_enabled: bool,
    pub sentry_traces_rate: Dec4,
    pub metrics_token_set: bool,
    /// Where Prometheus reads the numbers.
    pub metrics_path: String,
    pub active_timers: i64,
    pub pending_errors: i64,
    pub last_metrics_export_at: Option<Instant>,
    pub last_traces_export_at: Option<Instant>,
    pub install_id: String,
}

fn state_instant(r: &twb_core::Reader, key: &str) -> Result<Option<Instant>> {
    let value = store::get_state(r, key)?;
    match value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        Some(text) => Ok(Some(Instant::parse(text)?)),
        None => Ok(None),
    }
}

/// `GET /api/v1/monitoring/status`: what the monitoring screen shows.
pub async fn status(c: Ctx) -> Result<Json<MonitoringStatus>> {
    let _user = c.user()?;
    let reply = c
        .write(|tx| {
            let install_id = store::ensure_install_id(tx)?;
            let endpoint: String = tx.setting("otel_exporter_otlp_endpoint")?;
            let endpoint = endpoint.trim().to_owned();
            let otlp_token_set = !tx
                .secret_setting("otel_exporter_otlp_token")?
                .trim()
                .is_empty();
            let otel_configured = !endpoint.is_empty() && otlp_token_set;
            let dsn: String = tx.setting("sentry_dsn")?;
            let sentry_dsn_set = !dsn.trim().is_empty();
            let sentry_enabled = sentry::parse_dsn(&dsn).is_some();
            let metrics_token_set = !tx.secret_setting("metrics_token")?.trim().is_empty();
            Ok(MonitoringStatus {
                otlp_endpoint: endpoint,
                otlp_token_set,
                otel_configured,
                tracing_active: otel::is_otel_tracing_active(tx)?,
                metrics_active: otel::is_otel_metrics_active(tx)?,
                export_interval_ms: tx.setting("otel_metrics_export_interval_ms")?,
                deployment_env: otel::deployment_environment(tx)?,
                otel_debug_logging: tx.setting("otel_debug_logging")?,
                sentry_dsn_set,
                sentry_enabled,
                sentry_traces_rate: tx.setting("sentry_traces_rate")?,
                metrics_token_set,
                metrics_path: "/metrics".to_owned(),
                active_timers: metrics::active_timers_count(tx)?,
                pending_errors: sentry::pending_count(tx)?,
                last_metrics_export_at: state_instant(tx, "otel_last_metrics_export_at")?,
                last_traces_export_at: state_instant(tx, "otel_last_traces_export_at")?,
                install_id,
            })
        })
        .await?;
    Ok(Json(reply))
}
