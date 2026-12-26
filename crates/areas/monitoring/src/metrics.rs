//! Prometheus metrics (`/metrics`) and the shared metric tables of the monitoring area.
//!
//! Every sample lives in `monitoring_counters` or `monitoring_histograms`. Prometheus reads the
//! `tt_*` families; the OTLP exporter reads the old OpenTelemetry names (see `otel.rs`).

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use twb_core::{App, Instant, Reader, Result};

use crate::otel;
use crate::rules;

pub type Labels = BTreeMap<String, String>;

pub fn labels(pairs: &[(&str, &str)]) -> Labels {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

pub fn labels_json(labels: &Labels) -> Result<String> {
    Ok(serde_json::to_string(labels)?)
}

fn parse_labels(text: &str) -> Result<Labels> {
    Ok(serde_json::from_str(text)?)
}

/// Adds `delta` to a counter.
pub fn add_counter(
    c: &Connection,
    now: Instant,
    name: &str,
    labels: &Labels,
    delta: i64,
) -> Result<()> {
    let key = labels_json(labels)?;
    c.execute(
        "INSERT INTO monitoring_counters (name, labels, value, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (name, labels) DO UPDATE SET value = value + excluded.value,
             updated_at = excluded.updated_at",
        params![name, key, delta, now],
    )?;
    Ok(())
}

/// One observation of a histogram.
pub fn observe_histogram(
    c: &Connection,
    now: Instant,
    name: &str,
    labels: &Labels,
    bounds: &[f64],
    value: f64,
) -> Result<()> {
    let value = if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    };
    let key = labels_json(labels)?;
    let existing: Option<(String, String, i64, f64)> = c
        .query_row(
            "SELECT buckets, bounds, count, sum FROM monitoring_histograms WHERE name = ?1 AND labels = ?2",
            params![name, key],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )
        .optional()?;
    let (mut buckets, stored_bounds, mut count, mut sum): (Vec<i64>, Vec<f64>, i64, f64) =
        match existing {
            Some((buckets, stored_bounds, count, sum)) => (
                serde_json::from_str(&buckets)?,
                serde_json::from_str(&stored_bounds)?,
                count,
                sum,
            ),
            None => (vec![0; bounds.len() + 1], bounds.to_vec(), 0, 0.0),
        };
    if buckets.len() != stored_bounds.len() + 1 {
        buckets = vec![0; stored_bounds.len() + 1];
    }
    let index = stored_bounds
        .iter()
        .position(|bound| value <= *bound)
        .unwrap_or(stored_bounds.len());
    if let Some(slot) = buckets.get_mut(index) {
        *slot += 1;
    }
    count += 1;
    sum += value;
    let buckets_text = serde_json::to_string(&buckets)?;
    let bounds_text = serde_json::to_string(&stored_bounds)?;
    c.execute(
        "INSERT INTO monitoring_histograms (name, labels, buckets, bounds, count, sum, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (name, labels) DO UPDATE SET buckets = excluded.buckets,
             count = excluded.count, sum = excluded.sum, updated_at = excluded.updated_at",
        params![name, key, buckets_text, bounds_text, count, sum, now],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- Prometheus recording

/// `enable_query_logging: table` no; this is the old `REQUEST_COUNT` / `REQUEST_LATENCY` pair plus
/// the OpenTelemetry `http.server.*` metrics of `record_http_server_metrics`.
pub async fn record_http_request(
    app: &App,
    method: &str,
    endpoint: &str,
    status_code: u16,
    duration_s: f64,
) -> Result<()> {
    let (method, endpoint) = (method.to_owned(), endpoint.to_owned());
    let tracing_key = app.database_path().to_path_buf();
    app.write(move |tx| {
        otel::set_tracing_cached_for(&tracing_key, otel::is_otel_tracing_active(tx)?);
        let now = tx.now();
        add_counter(
            tx,
            now,
            "tt_requests_total",
            &labels(&[
                ("method", &method),
                ("endpoint", &endpoint),
                ("http_status", &status_code.to_string()),
            ]),
            1,
        )?;
        observe_histogram(
            tx,
            now,
            "tt_request_latency_seconds",
            &labels(&[("endpoint", &endpoint)]),
            rules::PROM_LATENCY_BOUNDARIES,
            duration_s,
        )?;
        otel::record_http_server_metrics_tx(tx, &method, &endpoint, status_code, duration_s)?;
        Ok(())
    })
    .await
}

/// `observe_scheduler_job`: the old `tt_scheduler_job_*` Prometheus metrics.
pub async fn observe_scheduler_job(
    app: &App,
    job_id: &str,
    success: bool,
    duration_s: f64,
) -> Result<()> {
    let job_id = job_id.to_owned();
    app.write(move |tx| observe_scheduler_job_tx(tx, &job_id, success, duration_s))
        .await
}

pub(crate) fn observe_scheduler_job_tx(
    r: &Reader,
    job_id: &str,
    success: bool,
    duration_s: f64,
) -> Result<()> {
    let now = r.now();
    let label = rules::safe_job_id(Some(job_id));
    observe_histogram(
        r,
        now,
        "tt_scheduler_job_duration_seconds",
        &labels(&[("job_id", &label)]),
        rules::JOB_DURATION_BOUNDARIES,
        duration_s,
    )?;
    let counter = if success {
        "tt_scheduler_job_success_total"
    } else {
        "tt_scheduler_job_failure_total"
    };
    add_counter(r, now, counter, &labels(&[("job_id", &label)]), 1)
}

/// `observe_outbound_http`: the old outbound HTTP Prometheus metrics.
pub async fn observe_outbound_http(
    app: &App,
    host: &str,
    outcome: &str,
    duration_s: f64,
) -> Result<()> {
    let host = host.to_owned();
    let outcome = outcome.to_owned();
    app.write(move |tx| {
        let now = tx.now();
        let host = rules::truncate_chars(&host.trim().to_ascii_lowercase(), 128);
        let host = if host.is_empty() {
            "unknown".to_owned()
        } else {
            host
        };
        let outcome = rules::truncate_chars(outcome.trim(), 32);
        let outcome = if outcome.is_empty() {
            "error".to_owned()
        } else {
            outcome
        };
        observe_histogram(
            tx,
            now,
            "tt_outbound_http_latency_seconds",
            &labels(&[("host", &host)]),
            rules::OUTBOUND_LATENCY_BOUNDARIES,
            duration_s,
        )?;
        add_counter(
            tx,
            now,
            "tt_outbound_http_requests_total",
            &labels(&[("host", &host), ("outcome", &outcome)]),
            1,
        )
    })
    .await
}

/// `_active_timers_callback`: the number of time entries with no end time.
pub fn active_timers_count(c: &Connection) -> Result<i64> {
    Ok(c.query_row(
        "SELECT count(*) FROM time_entries WHERE end_time IS NULL",
        [],
        |x| x.get(0),
    )?)
}

// ---------------------------------------------------------------- Prometheus text

struct Family {
    name: &'static str,
    help: &'static str,
    kind: &'static str,
}

const FAMILIES: &[Family] = &[
    Family {
        name: "tt_requests_total",
        help: "Total requests",
        kind: "counter",
    },
    Family {
        name: "tt_request_latency_seconds",
        help: "Request latency seconds",
        kind: "histogram",
    },
    Family {
        name: "tt_scheduler_job_success_total",
        help: "Scheduled jobs completed without raising",
        kind: "counter",
    },
    Family {
        name: "tt_scheduler_job_failure_total",
        help: "Scheduled jobs that raised an exception",
        kind: "counter",
    },
    Family {
        name: "tt_scheduler_job_duration_seconds",
        help: "Scheduled job wall-clock duration",
        kind: "histogram",
    },
    Family {
        name: "tt_outbound_http_requests_total",
        help: "Outbound integration HTTP requests",
        kind: "counter",
    },
    Family {
        name: "tt_outbound_http_latency_seconds",
        help: "Outbound integration HTTP latency",
        kind: "histogram",
    },
];

fn escape_label(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('"', "\\\"")
}

fn label_text(labels: &BTreeMap<String, String>) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = labels
        .iter()
        .map(|(k, v)| format!("{k}=\"{}\"", escape_label(v)))
        .collect();
    format!("{{{}}}", pairs.join(","))
}

fn with_label(labels: &Labels, key: &str, value: &str) -> BTreeMap<String, String> {
    let mut out = labels.clone();
    out.insert(key.to_owned(), value.to_owned());
    out
}

fn prom_float(value: f64) -> String {
    if value == 0.0 {
        "0".to_owned()
    } else {
        format!("{value}")
    }
}

/// The text Prometheus scrapes at `/metrics`.
pub fn prometheus_text(r: &Connection) -> Result<String> {
    let mut out = String::new();
    for family in FAMILIES {
        out.push_str(&format!(
            "# HELP {} {}\n# TYPE {} {}\n",
            family.name, family.help, family.name, family.kind
        ));
        if family.kind == "counter" {
            let mut q = r.prepare(
                "SELECT labels, value FROM monitoring_counters WHERE name = ?1 ORDER BY labels",
            )?;
            let rows = q
                .query_map([family.name], |x| {
                    Ok((x.get::<_, String>(0)?, x.get::<_, i64>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (text, value) in rows {
                let labels = parse_labels(&text)?;
                out.push_str(&format!(
                    "{}{} {}\n",
                    family.name,
                    label_text(&labels),
                    value
                ));
            }
        } else {
            let mut q = r.prepare(
                "SELECT labels, buckets, bounds, count, sum FROM monitoring_histograms
                 WHERE name = ?1 ORDER BY labels",
            )?;
            let rows = q
                .query_map([family.name], |x| {
                    Ok((
                        x.get::<_, String>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, String>(2)?,
                        x.get::<_, i64>(3)?,
                        x.get::<_, f64>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (text, buckets_text, bounds_text, count, sum) in rows {
                let labels = parse_labels(&text)?;
                let buckets: Vec<i64> = serde_json::from_str(&buckets_text)?;
                let bounds: Vec<f64> = serde_json::from_str(&bounds_text)?;
                let mut running = 0i64;
                for (index, bound) in bounds.iter().enumerate() {
                    running += buckets.get(index).copied().unwrap_or(0);
                    let bucket_labels = with_label(&labels, "le", &format!("{bound:?}"));
                    out.push_str(&format!(
                        "{}_bucket{} {}\n",
                        family.name,
                        label_text(&bucket_labels),
                        running
                    ));
                }
                // The +Inf bucket equals the count.
                let total: i64 = buckets.iter().sum();
                let inf_labels = with_label(&labels, "le", "+Inf");
                out.push_str(&format!(
                    "{}_bucket{} {}\n",
                    family.name,
                    label_text(&inf_labels),
                    total
                ));
                out.push_str(&format!(
                    "{}_sum{} {}\n",
                    family.name,
                    label_text(&labels),
                    prom_float(sum)
                ));
                out.push_str(&format!(
                    "{}_count{} {}\n",
                    family.name,
                    label_text(&labels),
                    count
                ));
            }
        }
    }
    Ok(out)
}

pub async fn prometheus(app: &App) -> Result<String> {
    app.read(|r| prometheus_text(r)).await
}
