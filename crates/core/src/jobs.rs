//! Clock jobs. The time of the last run is in the database, so a restart does not run a daily job twice;
//! a daily job that failed or was cut off is tried again the same day.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Timelike;
use rusqlite::OptionalExtension;

use crate::app::App;
use crate::error::{Error, Result};
use crate::events::contained;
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

/// A daily job that did not succeed waits this long before the next try.
const RETRY_SECONDS: i64 = 600;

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
    let (work, app_for_it) = (job.run.clone(), app.clone());
    let result = contained(async move { work(app_for_it).await }).await;
    let error = result.as_ref().err().map(|e| e.message.clone());
    let end = app.now();
    app.write(move |tx| {
        // A job that ends after midnight counts for the day it began: `last_success_at` is its
        // start, which decides the day of the next daily run.
        tx.execute(
            "UPDATE core_job_runs SET last_finished_at = ?1, ok = ?2, error = ?3,
                 last_success_at = CASE WHEN ?2 THEN ?5 ELSE last_success_at END WHERE name = ?4",
            rusqlite::params![end, error.is_none(), error, name, start],
        )?;
        Ok(())
    })
    .await?;
    result
}

async fn due(app: &App, job: &Job) -> Result<bool> {
    let (name, schedule, now) = (job.name, job.schedule, app.now());
    app.read(move |r| {
        let (last, success): (Option<Instant>, Option<Instant>) = r
            .query_row(
                "SELECT last_started_at, last_success_at FROM core_job_runs WHERE name = ?1",
                [name],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?
            .unwrap_or_default();
        Ok(match schedule {
            Schedule::Every(seconds) => last.is_none_or(|l| now.seconds_since(l) >= seconds as i64),
            Schedule::Daily { hour, minute } => {
                let tz = r.office_zone()?;
                let local = now.local(tz);
                (local.hour(), local.minute()) >= (hour, minute)
                    && success.is_none_or(|l| l.date_in(tz) < now.date_in(tz))
                    && last.is_none_or(|l| now.seconds_since(l) >= RETRY_SECONDS)
            }
        })
    })
    .await
}

/// Takes the job out of the list of the running ones, however its task ends.
struct Running(Arc<Mutex<HashSet<&'static str>>>, &'static str);

impl Drop for Running {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(self.1);
    }
}

/// Looks every few seconds for due jobs. A job that still runs is not started again.
pub(crate) async fn runner(app: App) {
    let running: Arc<Mutex<HashSet<&'static str>>> = Arc::default();
    let mut stop = app.stopped();
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        // Forget the finished ones.
        while tasks.try_join_next().is_some() {}
        for job in app.registry().jobs.clone() {
            if app.stopping() {
                break;
            }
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
                    let (app, mine) = (app.clone(), Running(running.clone(), name));
                    tasks.spawn(async move {
                        let _mine = mine;
                        if let Err(e) = run(&app, &job).await {
                            tracing::warn!("job {name} failed: {e}");
                        }
                    });
                }
                Ok(false) => {}
                Err(e) => tracing::warn!("job {name}: {e}"),
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            _ = stop.wait_for(|s| *s) => break,
        }
    }
    // Running jobs finish; `App::shutdown` sets the time limit.
    while tasks.join_next().await.is_some() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Area;
    use crate::testing::TestApp;

    fn jobs_area() -> Area {
        Area::new("j")
            .job(Job::daily("j.daily", 3, 10, |_| async { Ok(()) }))
            .job(Job::every("j.panics", 60, |_| async {
                panic!("a fault in a job")
            }))
    }

    async fn is_due(app: &TestApp, name: &str) -> bool {
        let job = app
            .app
            .registry()
            .jobs
            .iter()
            .find(|j| j.name == name)
            .cloned()
            .unwrap();
        due(&app.app, &job).await.unwrap()
    }

    #[tokio::test]
    async fn a_job_that_panics_is_recorded_and_can_run_again() {
        let app = TestApp::new(vec![jobs_area()]).await;
        for _ in 0..2 {
            assert!(run_job(&app.app, "j.panics").await.is_err());
        }
        let ok: bool = app
            .read(|r| {
                Ok(r.query_row(
                    "SELECT ok FROM core_job_runs WHERE name = 'j.panics'",
                    [],
                    |x| x.get(0),
                )?)
            })
            .await;
        assert!(!ok);
    }

    #[tokio::test]
    async fn a_daily_job_that_ends_after_midnight_counts_for_the_day_it_began() {
        let area = Area::new("j").job(Job::daily("j.midnight", 3, 10, |app| async move {
            // The job starts before midnight and finishes after it.
            app.clock()
                .set(Instant::parse("2026-03-05T00:05:00Z").unwrap());
            Ok(())
        }));
        let app = TestApp::new(vec![area]).await;
        app.set_now("2026-03-04T23:59:00Z");
        run_job(&app.app, "j.midnight").await.unwrap();
        // The next day's run is still due at the usual time.
        app.set_now("2026-03-05T03:10:00Z");
        assert!(is_due(&app, "j.midnight").await);
    }

    #[tokio::test]
    async fn a_daily_job_that_was_cut_off_runs_again_the_same_day() {
        let app = TestApp::new(vec![jobs_area()]).await;
        // Started at 09:59 and never finished: the program was stopped.
        app.write(|tx| {
            tx.execute(
                "INSERT INTO core_job_runs (name, last_started_at) VALUES ('j.daily', '2026-03-04T09:59:00Z')",
                [],
            )?;
            Ok(())
        })
        .await;
        assert!(!is_due(&app, "j.daily").await, "not at once");
        app.set_now("2026-03-04T10:15:00Z");
        assert!(is_due(&app, "j.daily").await);
        run_job(&app.app, "j.daily").await.unwrap();
        app.set_now("2026-03-04T23:00:00Z");
        assert!(!is_due(&app, "j.daily").await, "done for today");
        app.set_now("2026-03-05T03:10:00Z");
        assert!(is_due(&app, "j.daily").await);
    }
}
