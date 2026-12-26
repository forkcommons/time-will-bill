//! Area `monitoring`: error reports and metrics for the office's own server only.
//!
//! Off by default: nothing goes out until the office sets a Sentry DSN or an OpenTelemetry
//! address and token. `/metrics` gives the Prometheus text, with a key when the office sets one.

pub mod api;
pub mod hooks;
pub mod jobs;
pub mod metrics;
pub mod otel;
pub mod rules;
pub mod sentry;
pub mod store;

use twb_core::{App, Area, Job, Need, Result, Setting};

/// The office settings of the area (the old start settings and environment variables).
pub const SETTINGS: &[Setting] = &[
    Setting::bool(
        "enable_tracing",
        true,
        "Send traces to the OpenTelemetry server",
    )
    .changed_by("manage_telemetry"),
    Setting::bool(
        "enable_metrics",
        true,
        "Send metrics to the OpenTelemetry server",
    )
    .changed_by("manage_telemetry"),
    Setting::text(
        "otel_exporter_otlp_endpoint",
        "",
        "OpenTelemetry address (OTLP/HTTP)",
    )
    .changed_by("manage_telemetry"),
    Setting::secret("otel_exporter_otlp_token", "OpenTelemetry token")
        .changed_by("manage_telemetry"),
    Setting::int(
        "otel_metrics_export_interval_ms",
        "60000",
        "OpenTelemetry export interval in milliseconds",
    )
    .range(1, 86_400_000)
    .changed_by("manage_telemetry"),
    Setting::text("deployment_env", "production", "Deployment name").changed_by("manage_telemetry"),
    Setting::bool("otel_debug_logging", false, "Log export details").changed_by("manage_telemetry"),
    Setting::secret("sentry_dsn", "Error report address (Sentry DSN)")
        .changed_by("manage_telemetry"),
    Setting::dec(
        "sentry_traces_rate",
        "0",
        "Share of requests traced for error reports (0 to 1)",
    )
    .changed_by("manage_telemetry"),
    Setting::secret("metrics_token", "Key for the metrics address").changed_by("manage_telemetry"),
];

/// The keys of the settings page `monitoring`.
pub const PAGE_KEYS: &[&str] = &[
    "enable_tracing",
    "enable_metrics",
    "otel_exporter_otlp_endpoint",
    "otel_exporter_otlp_token",
    "otel_metrics_export_interval_ms",
    "deployment_env",
    "otel_debug_logging",
    "sentry_dsn",
    "sentry_traces_rate",
    "metrics_token",
];

pub fn area() -> Area {
    Area::new("monitoring")
        .routes(|r| {
            r.get(
                "/metrics",
                Need::public("Prometheus reads the numbers with the key of the office"),
                api::prometheus,
            )
            .get(
                "/api/v1/monitoring/status",
                Need::perm("manage_telemetry"),
                api::status,
            )
        })
        .settings(SETTINGS)
        .settings_page("monitoring", PAGE_KEYS)
        .hooks(hooks::hooks())
        .job(Job::every("monitoring.export", 10, jobs::export))
        .listen("*", jobs::on_event)
}

/// Clears the recorded metrics, spans and waiting errors (tests only, as the old `reset_for_testing`).
pub async fn reset_for_testing(app: &App) -> Result<()> {
    app.write(|tx| {
        for table in [
            "monitoring_counters",
            "monitoring_histograms",
            "monitoring_spans",
            "monitoring_errors",
            "monitoring_seen_webhooks",
            "monitoring_event_log",
        ] {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute("DELETE FROM monitoring_state WHERE key <> 'install_id'", [])?;
        Ok(())
    })
    .await
}

/// `force_flush` and `shutdown`: sends what waits now, whatever the interval says.
pub async fn shutdown(app: &App) -> Result<()> {
    otel::flush(app).await?;
    sentry::flush(app).await?;
    Ok(())
}

twb_core::export_types!("monitoring", api::MonitoringStatus);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "monitoring");
    }
}
