//! The three timed jobs of the old `app/utils/scheduled_tasks.py`:
//! `process_scheduled_reports` every hour, `send_weekly_summaries` on Monday at 08:00 and
//! `send_monthly_unpaid_hours_reports` on the first day of the month at 09:00.
//!
//! The weekly and monthly jobs write a marker in `timed_report_job_runs` in the same transaction
//! as the mails they queue, so a second run of the same day or month sends nothing twice.

use std::collections::BTreeMap;

use twb_core::rusqlite::params;
use twb_core::{App, Date, Dec4, Error, Result, Tx};

use crate::emails;
use crate::store;

/// Claims the marker of a job. `false`: it already ran for this day or month.
fn claim(tx: &Tx, job: &str, marker: &str) -> Result<bool> {
    let changed = tx.execute(
        "INSERT OR IGNORE INTO timed_report_job_runs (job, marker, ran_at) VALUES (?1, ?2, ?3)",
        params![job, marker, tx.now()],
    )?;
    Ok(changed == 1)
}

fn reports_url(tx: &Tx) -> Result<Option<String>> {
    let base: String = tx.setting("app_base_url").unwrap_or_default();
    let base = base.trim().trim_end_matches('/');
    Ok((!base.is_empty()).then(|| format!("{base}/reports")))
}

fn mail(tx: &Tx, to: &str, subject: &str, text: &str, html: &str) -> Result<bool> {
    let mail = twb_core::Mail {
        to: vec![to.to_owned()],
        subject: subject.to_owned(),
        text: text.to_owned(),
        html: Some(html.to_owned()),
        ..twb_core::Mail::default()
    };
    match mail.check() {
        Ok(()) => {
            tx.mail(&mail)?;
            Ok(true)
        }
        Err(error) => {
            tracing::warn!("Report mail to {to} skipped: {error}");
            Ok(false)
        }
    }
}

/// The old `process_scheduled_reports`: every active schedule whose next run is due.
pub async fn process_scheduled_reports(app: App) -> Result<()> {
    let now = app.now();
    let due: Vec<i64> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id FROM report_email_schedules
                 WHERE active = 1 AND next_run_at IS NOT NULL AND next_run_at <= ?1
                 ORDER BY next_run_at ASC, id ASC",
            )?;
            let rows = q.query_map([now], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<i64>>>()?)
        })
        .await?;
    let mut processed = 0usize;
    for id in due {
        if app.stopping() {
            break;
        }
        match store::generate_and_send_report(&app, id).await {
            Ok(outcome) => {
                processed += 1;
                tracing::info!(
                    "Scheduled report {id} sent to {} recipients",
                    outcome.sent_count
                );
            }
            Err(error) => {
                tracing::warn!("Scheduled report {id} was not sent: {error}");
            }
        }
    }
    tracing::info!("Processed {processed} scheduled reports");
    Ok(())
}

fn hours_1(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(1)
}

struct WeeklyTarget {
    id: i64,
    username: String,
    full_name: Option<String>,
    email: String,
}

fn weekly_in_tx(tx: &Tx, stopping: &App) -> Result<()> {
    let today = tx.today()?;
    // The old job ran on Monday at 08:00 (the scheduler runs daily jobs every day).
    if today.weekday_from_monday() != 0 {
        return Ok(());
    }
    let marker = today.to_string();
    if !claim(tx, "send_weekly_summaries", &marker)? {
        return Ok(());
    }
    let start_date = today.add_days(-7);
    let targets: Vec<WeeklyTarget> = {
        let mut q = tx.prepare(
            "SELECT id, username, full_name, email FROM users
             WHERE is_active = 1 AND email_notifications = 1 AND notification_weekly_summary = 1
               AND email IS NOT NULL AND trim(email) != '' ORDER BY id",
        )?;
        let rows = q.query_map([], |x| {
            Ok(WeeklyTarget {
                id: x.get(0)?,
                username: x.get(1)?,
                full_name: x.get(2)?,
                email: x.get(3)?,
            })
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let url = reports_url(tx)?;
    for target in targets {
        if stopping.stopping() {
            // Roll back the marker and the mails of this run; the job runs again later.
            return Err(Error::internal("the program is stopping"));
        }
        let entries: Vec<(Option<String>, i64)> = {
            let mut q = tx.prepare(
                "SELECT p.name, coalesce(t.duration_seconds, 0)
                 FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
                 WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.work_date BETWEEN ?2 AND ?3
                 ORDER BY t.start_time, t.id",
            )?;
            let rows = q.query_map(params![target.id, start_date, today], |x| {
                Ok((x.get::<_, Option<String>>(0)?, x.get::<_, i64>(1)?))
            })?;
            rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
        };
        if entries.is_empty() {
            continue;
        }
        let mut total_seconds = 0i64;
        let mut project_order: Vec<String> = Vec::new();
        let mut project_seconds: BTreeMap<String, i64> = BTreeMap::new();
        for (project, seconds) in &entries {
            total_seconds += seconds;
            if let Some(name) = project {
                if !project_seconds.contains_key(name) {
                    project_order.push(name.clone());
                }
                *project_seconds.entry(name.clone()).or_insert(0) += seconds;
            }
        }
        let mut projects: Vec<(String, i64)> = project_order
            .into_iter()
            .map(|name| {
                let seconds = project_seconds.get(&name).copied().unwrap_or(0);
                (name, seconds)
            })
            .collect();
        // Stable sort, as Python's sorted(key=hours, reverse=True).
        projects.sort_by_key(|item| std::cmp::Reverse(item.1));
        let projects_dec: Vec<(String, Dec4)> = projects
            .into_iter()
            .map(|(name, seconds)| Ok((name, hours_1(seconds)?)))
            .collect::<Result<_>>()?;
        let hours_worked = hours_1(total_seconds)?;
        let display_name = target
            .full_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(&target.username)
            .to_owned();
        let (subject, text, html) = emails::weekly_summary(
            &display_name,
            start_date,
            today,
            hours_worked,
            &projects_dec,
            url.as_deref(),
        );
        mail(tx, &target.email, &subject, &text, &html)?;
    }
    Ok(())
}

/// The old `send_weekly_summaries`: a summary of the last seven days for every active person who
/// chose `notification_weekly_summary`, when there are entries.
pub async fn send_weekly_summaries(app: App) -> Result<()> {
    let stopping = app.clone();
    app.write(move |tx| weekly_in_tx(tx, &stopping)).await
}

fn monthly_in_tx(tx: &Tx) -> Result<()> {
    let today = tx.today()?;
    if today.day() != 1 {
        return Ok(());
    }
    let marker = format!("{:04}-{:02}", today.year(), today.month());
    if !claim(tx, "send_monthly_unpaid_hours_reports", &marker)? {
        return Ok(());
    }
    let (start, end) = crate::rules::previous_month(today)?;
    let url = reports_url(tx)?;
    let groups =
        twb_salesreports::store::unpaid_hours_by_salesman(tx, Some(start), Some(end), "salesman")?;
    for (initial, summary) in groups {
        if initial == "_UNASSIGNED_" {
            continue;
        }
        let Some(email) = twb_salesreports::store::email_for_initial(tx, &initial)? else {
            tracing::warn!("No email mapping for salesman {initial}, skipping");
            continue;
        };
        let (subject, text, html) =
            emails::unpaid_hours_report(&initial, start, end, &summary, url.as_deref());
        mail(tx, &email, &subject, &text, &html)?;
    }
    Ok(())
}

/// The old `send_monthly_unpaid_hours_reports`: last month's unpaid hours for each salesman with
/// an email mapping in `twb_salesreports`.
pub async fn send_monthly_unpaid_hours_reports(app: App) -> Result<()> {
    app.write(monthly_in_tx).await
}

/// The week of a day in the marker table, for tests.
#[allow(dead_code)]
pub fn weekly_marker(day: Date) -> String {
    day.to_string()
}
