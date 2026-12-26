//! Clock jobs. The time of the last run is in the database, so a restart does not run a daily job twice.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Timelike;
use rusqlite::OptionalExtension;

use crate::app::App;
use crate::error::{Error, Result};
use crate::registry::{Job, Schedule};
use crate::time::Instant;

/// Runs one job now and records the run.
pub async fn run_job(app: &App, name: &str) -> Result<()> {
    let job = app
        .registry()
        .jobs
        .iter()
        .find(|j| j.name == name)
        .cloned()
        .ok_or_else(|| Error::not_found("No such job."))?;
    run(app, &job).await
}

async fn run(app: &App, job: &Job) -> Result<()> {
    let name = job.name;
    let start = app.now();
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO core_job_runs (name, last_started_at) VALUES (?1, ?2)
             ON CONFLICT (name) DO UPDATE SET last_started_at = ?2",
            (name, start),
        )?;
        Ok(())
    })
    .await?;
    let result = (job.run)(app.clone()).await;
    let error = result.as_ref().err().map(|e| e.message.clone());
    let end = app.now();
    app.write(move |tx| {
        tx.execute(
            "UPDATE core_job_runs SET last_finished_at = ?1, ok = ?2, error = ?3 WHERE name = ?4",
            rusqlite::params![end, error.is_none(), error, name],
        )?;
        Ok(())
    })
    .await?;
    result
}

async fn due(app: &App, job: &Job) -> Result<bool> {
    let (name, schedule, now) = (job.name, job.schedule, app.now());
    app.read(move |r| {
        let last: Option<Instant> = r
            .query_row(
                "SELECT last_started_at FROM core_job_runs WHERE name = ?1",
                [name],
                |x| x.get(0),
            )
            .optional()?
            .flatten();
        Ok(match schedule {
            Schedule::Every(seconds) => last.is_none_or(|l| now.seconds_since(l) >= seconds as i64),
            Schedule::Daily { hour, minute } => {
                let tz = r.office_zone()?;
                let local = now.local(tz);
                (local.hour(), local.minute()) >= (hour, minute)
                    && last.is_none_or(|l| l.date_in(tz) < now.date_in(tz))
            }
        })
    })
    .await
}

/// Looks every few seconds for due jobs. A job that still runs is not started again.
pub(crate) async fn runner(app: App) {
    let running: Arc<Mutex<HashSet<&'static str>>> = Arc::default();
    let mut stop = app.stopped();
    loop {
        for job in app.registry().jobs.clone() {
            let name = job.name;
            if running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(name)
            {
                continue;
            }
            match due(&app, &job).await {
                Ok(true) => {
                    running
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(name);
                    let (app, running) = (app.clone(), running.clone());
                    tokio::spawn(async move {
                        if let Err(e) = run(&app, &job).await {
                            tracing::warn!("job {name} failed: {e}");
                        }
                        running
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(name);
                    });
                }
                Ok(false) => {}
                Err(e) => tracing::warn!("job {name}: {e}"),
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
    }
}
