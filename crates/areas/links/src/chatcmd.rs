//! Shared chat slash-command handlers for Slack and Teams timer bots.
//! Old code: `app/services/chat_command_service.py`.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Dec4, Error, User};

fn hours_text(seconds: i64) -> String {
    match Dec4::hours_from_seconds(seconds).and_then(|h| h.round_to(2)) {
        Ok(h) => {
            let text = h.to_string();
            if let Some((whole, frac)) = text.split_once('.') {
                let trimmed = frac.trim_end_matches('0');
                if trimmed.is_empty() {
                    whole.to_owned()
                } else {
                    format!("{whole}.{trimmed}")
                }
            } else {
                text
            }
        }
        Err(_) => "0".to_owned(),
    }
}

async fn project_by_name_or_id(app: &App, argument: &str) -> Option<(i64, String)> {
    let argument = argument.trim().to_owned();
    if argument.is_empty() {
        return None;
    }
    let parsed = argument.parse::<i64>().ok();
    let needle = argument.to_ascii_lowercase();
    app.read(move |r| {
        if let Some(id) = parsed {
            let row: Option<String> = r
                .query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
                    x.get(0)
                })
                .optional()?;
            if let Some(name) = row {
                return Ok(Some((id, name)));
            }
        }
        let mut q = r.prepare("SELECT id, name FROM projects ORDER BY id")?;
        let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            if name.to_ascii_lowercase().contains(&needle) {
                return Ok(Some((id, name)));
            }
        }
        Ok(None)
    })
    .await
    .ok()
    .flatten()
}

/// Runs `start|stop|status|today` for a linked person (old `handle_timer_command`).
pub async fn handle_timer_command(app: &App, user: &User, text: &str) -> String {
    let raw = text.trim();
    let (subcommand, argument) = match raw.split_once(char::is_whitespace) {
        Some((first, rest)) => (first.to_ascii_lowercase(), rest.trim().to_owned()),
        None => (raw.to_ascii_lowercase(), String::new()),
    };
    match subcommand.as_str() {
        "start" => {
            if argument.is_empty() {
                return "Usage: `start <project name or ID>`".to_owned();
            }
            let Some((project_id, project_name)) = project_by_name_or_id(app, &argument).await else {
                return format!("Project not found: `{argument}`");
            };
            let user = user.clone();
            let result = app
                .write(move |tx| {
                    let id = project_id;
                    let actor = User::load(tx, user.id)?
                        .ok_or_else(|| Error::not_found("User not found"))?;
                    twb_time::store::start_timer(tx, &actor, Some(id), None, None, None, None, None)
                })
                .await;
            match result {
                Ok(_) => format!("Timer started for *{project_name}*."),
                Err(e) => format!("Could not start timer: {}", e.message),
            }
        }
        "stop" => {
            let user = user.clone();
            let result = app
                .write(move |tx| {
                    let actor = User::load(tx, user.id)?
                        .ok_or_else(|| Error::not_found("User not found"))?;
                    twb_time::store::stop_timer(tx, &actor, None, None)
                })
                .await;
            match result {
                Ok(entry) => {
                    format!("Timer stopped (duration {}).", entry.duration_formatted)
                }
                Err(e) => format!("Could not stop timer: {}", e.message),
            }
        }
        "status" => {
            let user_id = user.id;
            let active = app
                .read(move |r| twb_time::store::active_timer(r, user_id))
                .await;
            match active {
                Ok(Some(entry)) => {
                    let project: String = app
                        .read(move |r| {
                            let id = entry.project_id;
                            Ok(match id {
                                Some(pid) => r
                                    .query_row("SELECT name FROM projects WHERE id = ?1", [pid], |x| {
                                        x.get::<_, String>(0)
                                    })
                                    .optional()?
                                    .unwrap_or_else(|| "—".to_owned()),
                                None => "—".to_owned(),
                            })
                        })
                        .await
                        .unwrap_or_else(|_| "—".to_owned());
                    format!(
                        "Active timer on *{project}* (running {}).",
                        entry.duration_formatted
                    )
                }
                Ok(None) => "No active timer.".to_owned(),
                Err(e) => format!("Could not read the timer: {}", e.message),
            }
        }
        "today" => {
            let user = user.clone();
            let summary = app
                .read(move |r| {
                    let today = r.today_for(&user)?;
                    let mut q = r.prepare(
                        "SELECT coalesce(sum(duration_seconds), 0), count(DISTINCT project_id)
                         FROM time_entries WHERE user_id = ?1 AND work_date = ?2 AND end_time IS NOT NULL",
                    )?;
                    Ok(q.query_row(twb_core::rusqlite::params![user.id, today], |x| {
                        Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?))
                    })
                    .optional()?
                    .unwrap_or((0, 0)))
                })
                .await;
            match summary {
                Ok((seconds, projects)) => format!(
                    "Today: *{}h* across *{projects}* project(s).",
                    hours_text(seconds)
                ),
                Err(_) => "Could not fetch today's summary.".to_owned(),
            }
        }
        _ => "Available commands:\n• `start <project>` — start a timer\n• `stop` — stop the active timer\n• `status` — show the current timer\n• `today` — today's hours summary".to_owned(),
    }
}
