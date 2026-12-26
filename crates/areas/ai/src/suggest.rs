//! Deterministic time-entry suggestions and the keyword project suggestion.
//! The old program: `app/services/ai_suggestion_service.py`.

use std::collections::BTreeSet;

use chrono::Timelike;
use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Dec4, Error, Instant, Reader, Result};

/// One suggestion of `get_time_entry_suggestions`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Suggestion {
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    pub confidence: Dec4,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub priority: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub urgency: Option<String>,
    pub suggested_duration: Dec4,
}

/// One item of `/api/ai/suggest`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SuggestionItem {
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub notes: String,
    pub tags: String,
    pub billable: bool,
    pub confidence: String,
    pub source: String,
}

/// The coarse word for a confidence from 0 to 1.
pub fn confidence_label(confidence: Dec4) -> &'static str {
    if confidence >= Dec4::from_raw(7000) {
        "high"
    } else if confidence >= Dec4::from_raw(4000) {
        "medium"
    } else {
        "low"
    }
}

fn hours_of(seconds: Option<i64>) -> Dec4 {
    Dec4::hours_from_seconds(seconds.unwrap_or(0))
        .map(|h| h.round_to(2).unwrap_or(Dec4::ZERO))
        .unwrap_or(Dec4::ZERO)
}

fn min_one(value: Dec4) -> Dec4 {
    if value > Dec4::from_raw(10000) {
        Dec4::from_raw(10000)
    } else {
        value
    }
}

fn project_name(r: &Reader, id: i64) -> Result<Option<String>> {
    Ok(
        r.query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
            x.get(0)
        })
        .optional()?,
    )
}

fn task_name(r: &Reader, id: i64) -> Result<Option<String>> {
    Ok(
        r.query_row("SELECT name FROM tasks WHERE id = ?1", [id], |x| x.get(0))
            .optional()?,
    )
}

/// `_analyze_recent_patterns`: the project/task pairs of the last 30 days, most often first.
fn recent_patterns(r: &Reader, user_id: i64) -> Result<Vec<Suggestion>> {
    let cutoff = r.now().add_seconds(-30 * 86400);
    let mut q = r.prepare(
        "SELECT project_id, task_id, duration_seconds FROM time_entries
         WHERE user_id = ?1 AND start_time >= ?2 AND end_time IS NOT NULL
         ORDER BY start_time DESC LIMIT 100",
    )?;
    let entries: Vec<(Option<i64>, Option<i64>, Option<i64>)> = q
        .query_map(twb_core::rusqlite::params![user_id, cutoff], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    type PairCount = ((Option<i64>, Option<i64>), i64);
    let mut counted: Vec<PairCount> = Vec::new();
    for (project_id, task_id, _) in &entries {
        let key = (*project_id, *task_id);
        match counted.iter_mut().find(|(k, _)| *k == key) {
            Some((_, count)) => *count += 1,
            None => counted.push((key, 1)),
        }
    }
    counted.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut out = Vec::new();
    for ((project_id, task_id), count) in counted.into_iter().take(3) {
        let Some(project_id) = project_id else {
            continue;
        };
        let Some(name) = project_name(r, project_id)? else {
            continue;
        };
        let relevant: Vec<Dec4> = entries
            .iter()
            .filter(|(pid, tid, _)| {
                *pid == Some(project_id) && (task_id.is_none() || *tid == task_id)
            })
            .map(|(_, _, seconds)| hours_of(*seconds))
            .collect();
        let duration = if relevant.is_empty() {
            Dec4::from_int(2).expect("two")
        } else {
            let sum = Dec4::sum(relevant.iter().copied())?;
            let count_dec = Dec4::from_int(relevant.len() as i64)?;
            sum.div_to(count_dec, 4)?
        };
        let confidence = min_one(Dec4::from_raw(count.saturating_mul(1000)));
        out.push(Suggestion {
            kind: "pattern".to_owned(),
            confidence,
            project_id: Some(project_id),
            project_name: Some(name),
            task_id,
            task_name: match task_id {
                Some(id) => task_name(r, id)?,
                None => None,
            },
            reason: format!("You've logged time here {count} times recently"),
            priority: None,
            urgency: None,
            suggested_duration: duration,
        });
    }
    Ok(out)
}

/// `_suggest_from_active_tasks`: assigned todo / in-progress tasks not logged today.
fn active_tasks(r: &Reader, user_id: i64) -> Result<Vec<Suggestion>> {
    let today = r.today()?;
    let mut q = r.prepare(
        "SELECT t.id, t.name, t.project_id, p.name, t.priority, t.estimated_hours
         FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id AND ta.user_id = ?1
         LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.status IN ('todo', 'in_progress')
         ORDER BY t.priority DESC, t.created_at DESC LIMIT 5",
    )?;
    type ActiveTaskRow = (i64, String, i64, Option<String>, String, Option<Dec4>);
    let tasks: Vec<ActiveTaskRow> = q
        .query_map([user_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, name, project_id, project_name, priority, estimated) in tasks {
        let logged: i64 = r.query_row(
            "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND task_id = ?2 AND work_date = ?3",
            twb_core::rusqlite::params![user_id, id, today],
            |row| row.get(0),
        )?;
        if logged > 0 {
            continue;
        }
        let duration = estimated
            .filter(|h| *h > Dec4::ZERO)
            .unwrap_or_else(|| Dec4::from_int(2).expect("two"));
        out.push(Suggestion {
            kind: "active_task".to_owned(),
            confidence: Dec4::from_raw(8000),
            project_id: Some(project_id),
            project_name,
            task_id: Some(id),
            task_name: Some(name.clone()),
            reason: format!("Active task: {name}"),
            priority: Some(priority),
            urgency: None,
            suggested_duration: duration,
        });
    }
    Ok(out)
}

/// `_suggest_by_time_pattern`: the project usually worked on at this hour of the day.
fn time_pattern(r: &Reader, user_id: i64) -> Result<Vec<Suggestion>> {
    let tz = r.office_zone()?;
    let current_hour = r.now().local(tz).hour();
    let cutoff = r.now().add_seconds(-30 * 86400);
    let mut q = r.prepare(
        "SELECT project_id, start_time FROM time_entries
         WHERE user_id = ?1 AND start_time >= ?2 AND end_time IS NOT NULL",
    )?;
    let rows: Vec<(Option<i64>, Instant)> = q
        .query_map(twb_core::rusqlite::params![user_id, cutoff], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut counted: Vec<(Option<i64>, i64)> = Vec::new();
    for (project_id, start) in rows {
        if start.local(tz).hour() != current_hour {
            continue;
        }
        match counted.iter_mut().find(|(k, _)| *k == project_id) {
            Some((_, count)) => *count += 1,
            None => counted.push((project_id, 1)),
        }
    }
    let mut most: Option<(Option<i64>, i64)> = None;
    for item in counted {
        if most.as_ref().is_none_or(|(_, top)| item.1 > *top) {
            most = Some(item);
        }
    }
    let Some((project_id, _)) = most else {
        return Ok(Vec::new());
    };
    let Some(project_id) = project_id else {
        return Ok(Vec::new());
    };
    let Some(name) = project_name(r, project_id)? else {
        return Ok(Vec::new());
    };
    Ok(vec![Suggestion {
        kind: "time_pattern".to_owned(),
        confidence: Dec4::from_raw(6000),
        project_id: Some(project_id),
        project_name: Some(name.clone()),
        task_id: None,
        task_name: None,
        reason: format!("You usually work on {name} around this time"),
        priority: None,
        urgency: None,
        suggested_duration: Dec4::from_int(2).expect("two"),
    }])
}

/// `_suggest_by_deadlines`: assigned tasks due in the coming seven days.
fn deadlines(r: &Reader, user_id: i64) -> Result<Vec<Suggestion>> {
    let today = r.today()?;
    let upcoming = today.add_days(7);
    let mut q = r.prepare(
        "SELECT t.id, t.name, t.project_id, p.name, t.due_date, t.estimated_hours
         FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id AND ta.user_id = ?1
         LEFT JOIN projects p ON p.id = t.project_id
         WHERE t.status IN ('todo', 'in_progress') AND t.due_date IS NOT NULL AND t.due_date <= ?2
         ORDER BY t.due_date ASC LIMIT 3",
    )?;
    type DeadlineTaskRow = (
        i64,
        String,
        i64,
        Option<String>,
        twb_core::Date,
        Option<Dec4>,
    );
    let tasks: Vec<DeadlineTaskRow> = q
        .query_map(twb_core::rusqlite::params![user_id, upcoming], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, name, project_id, project_name, due, estimated) in tasks {
        let days = due.days_since(today);
        let urgent = days <= 2;
        let duration = estimated
            .filter(|h| *h > Dec4::ZERO)
            .unwrap_or_else(|| Dec4::from_int(4).expect("four"));
        out.push(Suggestion {
            kind: "deadline".to_owned(),
            confidence: Dec4::from_raw(if urgent { 9000 } else { 7000 }),
            project_id: Some(project_id),
            project_name,
            task_id: Some(id),
            task_name: Some(name),
            reason: format!("Deadline in {days} days"),
            priority: None,
            urgency: Some(if urgent { "high" } else { "medium" }.to_owned()),
            suggested_duration: duration,
        });
    }
    Ok(out)
}

fn type_priority(kind: &str) -> i64 {
    match kind {
        "deadline" => 4,
        "active_task" => 3,
        "pattern" => 2,
        "time_pattern" => 1,
        _ => 0,
    }
}

fn deduplicate(suggestions: Vec<Suggestion>) -> Vec<Suggestion> {
    let mut seen: BTreeSet<(Option<i64>, Option<i64>)> = BTreeSet::new();
    suggestions
        .into_iter()
        .filter(|s| seen.insert((s.project_id, s.task_id)))
        .collect()
}

/// `get_time_entry_suggestions`: the four sources together, deduplicated and ranked.
pub fn get_time_entry_suggestions(
    r: &Reader,
    user_id: i64,
    limit: usize,
) -> Result<Vec<Suggestion>> {
    let mut all = Vec::new();
    all.extend(recent_patterns(r, user_id)?.into_iter().take(limit));
    all.extend(active_tasks(r, user_id)?.into_iter().take(limit));
    all.extend(time_pattern(r, user_id)?.into_iter().take(limit));
    all.extend(deadlines(r, user_id)?.into_iter().take(limit));
    let mut unique = deduplicate(all);
    unique.sort_by(|a, b| {
        b.confidence
            .raw()
            .cmp(&a.confidence.raw())
            .then_with(|| type_priority(&b.kind).cmp(&type_priority(&a.kind)))
            .then_with(|| {
                let au = a.urgency.as_deref() == Some("high");
                let bu = b.urgency.as_deref() == Some("high");
                bu.cmp(&au)
            })
    });
    unique.truncate(limit);
    Ok(unique)
}

/// The items of `/api/ai/suggest` from the deterministic suggestions, with the last entry's fields.
pub fn deterministic_payload(r: &Reader, user_id: i64) -> Result<Vec<SuggestionItem>> {
    let suggestions = get_time_entry_suggestions(r, user_id, 5)?;
    let mut out = Vec::new();
    for item in suggestions {
        let Some(project_id) = item.project_id else {
            continue;
        };
        let last = match item.task_id {
            Some(task_id) => r
                .query_row(
                    "SELECT notes, tags, billable FROM time_entries
                     WHERE user_id = ?1 AND project_id = ?2 AND task_id = ?3 AND end_time IS NOT NULL
                     ORDER BY start_time DESC LIMIT 1",
                    twb_core::rusqlite::params![user_id, project_id, task_id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, bool>(2)?,
                        ))
                    },
                )
                .optional()?,
            None => r
                .query_row(
                    "SELECT notes, tags, billable FROM time_entries
                     WHERE user_id = ?1 AND project_id = ?2 AND task_id IS NULL AND end_time IS NOT NULL
                     ORDER BY start_time DESC LIMIT 1",
                    twb_core::rusqlite::params![user_id, project_id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, bool>(2)?,
                        ))
                    },
                )
                .optional()?,
        };
        let (notes, tags, billable) = match last {
            Some((notes, tags, billable)) => (
                notes.unwrap_or_default(),
                tags.unwrap_or_default(),
                billable,
            ),
            None => (String::new(), String::new(), true),
        };
        out.push(SuggestionItem {
            project_id: Some(project_id),
            project_name: item.project_name,
            task_id: item.task_id,
            task_name: item.task_name,
            notes,
            tags,
            billable,
            confidence: confidence_label(item.confidence).to_owned(),
            source: "deterministic".to_owned(),
        });
    }
    Ok(out)
}

/// A project guess from keywords (`get_project_suggestion`).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ProjectSuggestion {
    pub project_id: i64,
    pub project_name: String,
    pub confidence: Dec4,
    pub reason: String,
}

/// `get_project_suggestion`: project name and description words matched against the text.
pub fn get_project_suggestion(
    r: &Reader,
    description: &str,
    user_id: i64,
) -> Result<Option<ProjectSuggestion>> {
    let lower = description.to_lowercase();
    let mut q = r.prepare(
        "SELECT DISTINCT p.id, p.name, coalesce(p.description, '')
         FROM projects p JOIN time_entries e ON e.project_id = p.id
         WHERE e.user_id = ?1",
    )?;
    let projects: Vec<(i64, String, String)> = q
        .query_map([user_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let words: Vec<&str> = lower.split_whitespace().collect();
    let mut best: Option<(i64, i64, String)> = None;
    for (id, name, description_text) in projects {
        let name_lower = name.to_lowercase();
        let desc_lower = description_text.to_lowercase();
        let mut score = 0i64;
        for word in &words {
            if word.chars().count() > 3 {
                if name_lower.contains(word) {
                    score += 2;
                }
                if desc_lower.contains(word) {
                    score += 1;
                }
            }
        }
        if best
            .as_ref()
            .is_none_or(|(_, best_score, _)| score > *best_score)
        {
            best = Some((id, score, name));
        }
    }
    match best {
        Some((id, score, name)) if score > 0 => Ok(Some(ProjectSuggestion {
            project_id: id,
            project_name: name,
            confidence: min_one(Dec4::from_raw(score.saturating_mul(2000))),
            reason: "Keyword match with project name/description".to_owned(),
        })),
        _ => Ok(None),
    }
}

/// Errors from the AI helper itself that a caller may treat as "AI unavailable".
pub fn is_ai_service_error(error: &Error) -> bool {
    matches!(
        error.code,
        "ai_disabled"
            | "ai_not_configured"
            | "ai_missing_api_key"
            | "ai_timeout"
            | "ai_unreachable"
            | "ai_provider_error"
            | "ai_invalid_response"
            | "validation_error"
    )
}
