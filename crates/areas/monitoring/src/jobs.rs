//! The clock job and the event listener of the monitoring area.
//!
//! The job runs every 10 seconds: it records the job runs and webhook deliveries that happened
//! (read from the tables), flushes waiting error reports, and exports to OpenTelemetry when the
//! export interval of the office setting has passed. It is safe to run twice.

use std::collections::BTreeMap;

use serde_json::Value;
use twb_core::{App, Event, Instant, Result};

use crate::otel;
use crate::sentry;
use crate::store;

async fn observe_jobs(app: &App) -> Result<()> {
    app.write(|tx| {
        let seen_text = store::get_state(tx, "job_seen")?;
        let mut seen: BTreeMap<String, String> = match seen_text {
            Some(text) if !text.trim().is_empty() => serde_json::from_str(&text)?,
            _ => BTreeMap::new(),
        };
        let rows = {
            let mut q = tx.prepare(
                "SELECT name, last_started_at, last_finished_at, ok FROM core_job_runs ORDER BY name",
            )?;
            q.query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, Option<String>>(1)?,
                    x.get::<_, Option<String>>(2)?,
                    x.get::<_, Option<i64>>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut changed = false;
        for (name, started, finished, ok) in rows {
            let Some(finished_text) = finished else {
                continue;
            };
            let signature = format!(
                "{}|{}|{}",
                started.as_deref().unwrap_or(""),
                finished_text,
                ok.map(|v| v != 0).unwrap_or(false)
            );
            if seen.get(&name) == Some(&signature) {
                continue;
            }
            let finish = Instant::parse(&finished_text)?;
            let start = match started.as_deref() {
                Some(text) => Instant::parse(text)?,
                None => finish,
            };
            let duration = finish.seconds_since(start).max(0) as f64;
            let success = ok.unwrap_or(0) != 0;
            crate::metrics::observe_scheduler_job_tx(tx, &name, success, duration)?;
            otel::record_background_job_outcome_tx(tx, &name, success)?;
            seen.insert(name, signature);
            changed = true;
        }
        if changed {
            let text = serde_json::to_string(&seen)?;
            store::set_state(tx, "job_seen", &text)?;
        }
        Ok(())
    })
    .await
}

async fn observe_webhooks(app: &App) -> Result<()> {
    app.write(|tx| {
        let rows = {
            let mut q = tx.prepare(
                "SELECT d.id, d.event_type, d.status FROM webhook_deliveries d
                 LEFT JOIN monitoring_seen_webhooks s ON s.delivery_id = d.id
                 WHERE d.completed_at IS NOT NULL AND (s.status IS NULL OR s.status <> d.status)
                 ORDER BY d.id",
            )?;
            q.query_map([], |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (id, event_type, status) in rows {
            match status.as_str() {
                "success" => otel::record_webhook_delivery_tx(tx, &event_type, true)?,
                "failed" | "retrying" => otel::record_webhook_delivery_tx(tx, &event_type, false)?,
                _ => {}
            }
            tx.execute(
                "INSERT INTO monitoring_seen_webhooks (delivery_id, status) VALUES (?1, ?2)
                 ON CONFLICT (delivery_id) DO UPDATE SET status = excluded.status",
                twb_core::rusqlite::params![id, status],
            )?;
        }
        Ok(())
    })
    .await
}

/// The job `monitoring.export`.
pub async fn export(app: App) -> Result<()> {
    if app.stopping() {
        return Ok(());
    }
    observe_jobs(&app).await?;
    if app.stopping() {
        return Ok(());
    }
    observe_webhooks(&app).await?;
    if app.stopping() {
        return Ok(());
    }
    sentry::flush(&app).await?;
    if app.stopping() {
        return Ok(());
    }
    otel::export_if_due(&app).await?;
    Ok(())
}

fn record_event(tx: &twb_core::Reader, event: &Event) -> Result<()> {
    let inserted = tx.execute(
        "INSERT OR IGNORE INTO monitoring_event_log (event_id) VALUES (?1)",
        [event.id],
    )?;
    if inserted == 0 {
        return Ok(());
    }
    match event.name.as_str() {
        "invoice.created" => otel::record_invoice_created_tx(tx)?,
        other if other.starts_with("report.") => otel::record_report_generated_tx(tx)?,
        other if other.starts_with("export.") => {
            if let Some(seconds) = event
                .payload
                .get("duration_seconds")
                .and_then(Value::as_f64)
            {
                let kind = event
                    .payload
                    .get("export_kind")
                    .or_else(|| event.payload.get("export_type"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        other
                            .strip_prefix("export.")
                            .filter(|k| !k.is_empty())
                            .unwrap_or("export")
                            .to_owned()
                    });
                otel::record_export_duration_seconds_tx(tx, seconds, &kind)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Every event: the business metrics the old program recorded around invoices, reports and exports.
pub async fn on_event(app: App, event: Event) -> Result<()> {
    let relevant = event.name == "invoice.created"
        || event.name.starts_with("report.")
        || event.name.starts_with("export.");
    if !relevant {
        return Ok(());
    }
    let active = app.read(otel::is_otel_metrics_active).await?;
    if !active {
        return Ok(());
    }
    let event_for_write = event.clone();
    app.write(move |tx| record_event(tx, &event_for_write))
        .await
}
