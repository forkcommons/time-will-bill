//! Reminders and the two clock jobs: missed clock-in mails (old `process_missed_clock_in`,
//! `send_missed_clock_in_email`) and the working time limit check with stale session auto-close
//! (old `check_working_time_limits`, `send_working_time_limit_exceeded_email`), plus the helpers
//! of `app/services/notification_service.py`.

use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Date, Dec4, Mail, Reader, Result, Tx};

use crate::limits;
use crate::model::Violation;
use crate::store;

/// Old `parse_hhmm`: "HH:MM" (hour 0-23, minute 0-59).
pub fn parse_hhmm(raw: Option<&str>) -> Option<(u32, u32)> {
    let text = raw?.trim();
    let (hour_part, minute_part) = text.split_once(':')?;
    if hour_part.is_empty() || hour_part.len() > 2 || minute_part.len() != 2 {
        return None;
    }
    if !hour_part.bytes().all(|b| b.is_ascii_digit())
        || !minute_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hour: u32 = hour_part.parse().ok()?;
    let minute: u32 = minute_part.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

/// Old `_in_time_slot_after`: true in `[target, target + slot)`.
pub fn in_time_slot_after(
    local_now: chrono::NaiveDateTime,
    target_hour: u32,
    target_minute: u32,
    slot_minutes: u32,
) -> bool {
    use chrono::Timelike;
    let now = local_now.hour() * 3600 + local_now.minute() * 60 + local_now.second();
    let target = target_hour * 3600 + target_minute * 60;
    now >= target && now < target + slot_minutes * 60
}

/// Old `is_expected_work_day`: Monday to Friday, no company holiday, no approved time off.
pub fn is_expected_work_day(r: &Reader, user_id: i64, work_date: Date) -> Result<bool> {
    if work_date.is_weekend() {
        return Ok(false);
    }
    let holiday: Option<i64> = r
        .query_row(
            "SELECT id FROM company_holidays WHERE enabled = 1 AND start_date <= ?1 AND end_date >= ?1 LIMIT 1",
            [work_date],
            |x| x.get(0),
        )
        .optional()?;
    if holiday.is_some() {
        return Ok(false);
    }
    let off: Option<i64> = r
        .query_row(
            "SELECT id FROM time_off_requests
             WHERE user_id = ?1 AND status = 'approved' AND start_date <= ?2 AND end_date >= ?2 LIMIT 1",
            params![user_id, work_date],
            |x| x.get(0),
        )
        .optional()?;
    Ok(off.is_none())
}

fn display_name(username: &str, full_name: Option<&str>) -> String {
    match full_name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => name.to_owned(),
        None => username.to_owned(),
    }
}

fn base_url(tx: &Tx) -> String {
    tx.setting::<String>("app_base_url")
        .unwrap_or_default()
        .trim()
        .trim_end_matches('/')
        .to_owned()
}

/// Old `send_missed_clock_in_email`.
pub fn send_missed_clock_in_email(
    tx: &Tx,
    email: &str,
    subject: &str,
    text: &str,
    html: Option<&str>,
) -> Result<()> {
    let mut mail = Mail::to(email, subject, text);
    mail.html = html.map(str::to_owned);
    tx.mail(&mail)?;
    Ok(())
}

/// Old `process_missed_clock_in`: one mail per person and day in the reminder slot.
pub async fn process_missed_clock_in(app: App) -> Result<()> {
    let app_for_tx = app.clone();
    app.write(move |tx| {
        let disabled: String = tx.setting("disabled_module_ids").unwrap_or_default();
        let disabled: Vec<String> = serde_json::from_str(&disabled).unwrap_or_default();
        if disabled.iter().any(|id| id == "workday") {
            return Ok(());
        }
        let slot_minutes: u32 = 30;
        let default_at = "09:30";
        let now = tx.now();
        let office = tx.office_zone()?;
        let base = base_url(tx);
        type Person = (i64, String, Option<String>, String, Option<String>, Option<String>);
        let people: Vec<Person> = {
            let mut q = tx.prepare(
                "SELECT id, username, full_name, email, timezone, smart_notify_missed_clock_in_at
                 FROM users
                 WHERE is_active = 1 AND email_notifications = 1 AND notification_missed_clock_in = 1
                   AND email IS NOT NULL AND email <> '' ORDER BY id",
            )?;
            let rows = q.query_map([], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?, x.get(5)?))
            })?;
            rows.collect::<twb_core::rusqlite::Result<_>>()?
        };
        for (id, username, full_name, email, timezone, at) in people {
            if app_for_tx.stopping() {
                break;
            }
            let tz = timezone
                .as_deref()
                .and_then(|name| twb_core::time::zone(name).ok())
                .unwrap_or(office);
            let local = now.local(tz);
            let reminder = parse_hhmm(at.as_deref())
                .or_else(|| parse_hhmm(Some(default_at)))
                .unwrap_or((9, 30));
            if !in_time_slot_after(local, reminder.0, reminder.1, slot_minutes) {
                continue;
            }
            let today = Date::from_chrono(local.date());
            if !is_expected_work_day(tx, id, today)? {
                continue;
            }
            if store::has_workday_started_today(tx, id, today)? {
                continue;
            }
            let added = tx.execute(
                "INSERT OR IGNORE INTO workday_missed_clock_in_runs (user_id, local_date, sent_at)
                 VALUES (?1, ?2, ?3)",
                params![id, today, now],
            )?;
            if added == 0 {
                continue;
            }
            let display = display_name(&username, full_name.as_deref());
            let mut link_lines = Vec::new();
            let mut html_links = Vec::new();
            if !base.is_empty() {
                link_lines.push(format!("Dashboard: {base}/"));
                link_lines.push(format!(
                    "Attendance history (request a correction if needed): {base}/workday"
                ));
                html_links.push(format!("<a href=\"{base}/\">Open Dashboard</a>"));
                html_links.push(format!(
                    "<a href=\"{base}/workday\">Attendance history</a>"
                ));
            }
            let links_text = if link_lines.is_empty() {
                "\n".to_owned()
            } else {
                format!("\n{}\n", link_lines.join("\n"))
            };
            let html_links_block = if html_links.is_empty() {
                String::new()
            } else {
                format!("<p>{}</p>", html_links.join(" · "))
            };
            let text = format!(
                "Hello {display},\n\nYou have not started your workday yet. Press Start Workday when you begin working.\n{links_text}\n---\nTime Will Bill\n"
            );
            let html = format!(
                "<p>Hello {display},</p>\n<p>You have not started your workday yet. Press <strong>Start Workday</strong> when you begin working.</p>\n{html_links_block}\n<p style=\"color:#64748b;font-size:0.875rem;\">— Time Will Bill</p>"
            );
            send_missed_clock_in_email(
                tx,
                &email,
                "Reminder: start your workday",
                &text,
                Some(&html),
            )?;
        }
        Ok(())
    })
    .await
}

fn hours1(value: Dec4) -> String {
    value.format(1).unwrap_or_else(|_| value.to_string())
}

/// Old `send_working_time_limit_exceeded_email`.
pub fn send_working_time_limit_exceeded_email(
    tx: &Tx,
    email: &str,
    display: &str,
    violation: &Violation,
) -> Result<()> {
    let period_label = if violation.period_type == "daily" {
        "daily"
    } else {
        "weekly"
    };
    let subject = format!("Working time limit exceeded ({period_label})");
    let base = base_url(tx);
    let justify_url = if base.is_empty() {
        None
    } else {
        Some(format!("{base}/working-time/violations/{}", violation.id))
    };
    let justify_block = match &justify_url {
        Some(url) => format!("\nPlease provide a brief justification in Time Will Bill:\n{url}\n"),
        None => "\nPlease provide a brief justification in Time Will Bill.\n".to_owned(),
    };
    let text = format!(
        "Hello {display},\n\nYou have exceeded your {period_label} working time limit.\n\nPeriod: {} to {}\nLimit: {} hours\nActual: {} hours\nOver by: {} hours\n{justify_block}\n---\nTime Will Bill\n",
        violation.period_start,
        violation.period_end,
        hours1(violation.limit_hours),
        hours1(violation.actual_hours),
        hours1(violation.hours_over),
    );
    let html = match &justify_url {
        Some(url) => format!(
            "<p>Hello {display},</p>\n<p>You have exceeded your {period_label} working time limit.</p>\n<p>Period: {} to {}<br>Limit: {} hours<br>Actual: {} hours<br>Over by: {} hours</p>\n<p><a href=\"{url}\">Submit a justification</a></p>\n<p style=\"color:#64748b;font-size:0.875rem;\">— Time Will Bill</p>",
            violation.period_start,
            violation.period_end,
            hours1(violation.limit_hours),
            hours1(violation.actual_hours),
            hours1(violation.hours_over),
        ),
        None => format!(
            "<p>Hello {display},</p>\n<p>You have exceeded your {period_label} working time limit.</p>\n<p>Period: {} to {}<br>Limit: {} hours<br>Actual: {} hours<br>Over by: {} hours</p>\n<p>Please provide a brief justification in Time Will Bill.</p>\n<p style=\"color:#64748b;font-size:0.875rem;\">— Time Will Bill</p>",
            violation.period_start,
            violation.period_end,
            hours1(violation.limit_hours),
            hours1(violation.actual_hours),
            hours1(violation.hours_over),
        ),
    };
    let mut mail = Mail::to(email, subject, text);
    mail.html = Some(html);
    tx.mail(&mail)?;
    Ok(())
}

/// Old `check_working_time_limits`: auto-close stale workdays, then check limits and mail.
pub async fn check_working_time_limits(app: App) -> Result<()> {
    let app_for_tx = app.clone();
    app.write(move |tx| {
        let disabled: String = tx.setting("disabled_module_ids").unwrap_or_default();
        let disabled: Vec<String> = serde_json::from_str(&disabled).unwrap_or_default();
        if disabled.iter().any(|id| id == "workday") {
            return Ok(());
        }
        let limits_enabled: bool = tx.setting("hour_limits_enabled").unwrap_or(true);
        store::auto_close_stale_sessions(tx, 18)?;
        // Old check_working_time_limits: with compliance on, keep the attendance days of approved
        // time off and company holidays in step (FIXLIST 118: timeoff asks through events).
        let compliance_enabled: bool = tx.setting("compliance_enabled").unwrap_or(false);
        if compliance_enabled {
            let today = tx.today()?;
            store::apply_time_off_attendance(tx, store::TimeOffAttendance::AllApproved(None))?;
            store::apply_time_off_attendance(
                tx,
                store::TimeOffAttendance::Holidays {
                    start: today.add_days(-7),
                    end: today.add_days(365),
                },
            )?;
        }
        if !limits_enabled {
            return Ok(());
        }
        let email_enabled: bool = tx.setting("hour_limit_email_enabled").unwrap_or(true);
        type Person = (i64, String, Option<String>, String);
        let people: Vec<Person> = {
            let mut q = tx.prepare(
                "SELECT id, username, full_name, email FROM users
                 WHERE is_active = 1 AND email_notifications = 1 AND email IS NOT NULL AND email <> ''
                 ORDER BY id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))?;
            rows.collect::<twb_core::rusqlite::Result<_>>()?
        };
        let now = tx.now();
        for (id, username, full_name, email) in people {
            if app_for_tx.stopping() {
                break;
            }
            let new_violations = limits::check_user_limits(tx, id)?;
            if !email_enabled {
                continue;
            }
            let display = display_name(&username, full_name.as_deref());
            for violation in new_violations {
                send_working_time_limit_exceeded_email(tx, &email, &display, &violation)?;
                tx.execute(
                    "UPDATE working_time_violations SET notified_at = ?1 WHERE id = ?2",
                    params![now, violation.id],
                )?;
            }
        }
        Ok(())
    })
    .await
}
