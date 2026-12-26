//! The rules of a task, as app/models/task.py, app/models/milestone.py and app/routes/tasks.py:
//! statuses, priority, money and progress. Exact numbers only.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Dec4, Error, Result};

pub const PRIORITIES: [&str; 4] = ["low", "medium", "high", "urgent"];
/// The statuses the old screens offered when the office configured no Kanban columns.
pub const DEFAULT_STATUSES: [&str; 5] = ["todo", "in_progress", "review", "done", "cancelled"];
/// The last fallback of `KanbanColumn.get_valid_status_keys` (includes `on_hold`).
pub const FALLBACK_STATUSES: [&str; 6] = [
    "todo",
    "in_progress",
    "review",
    "done",
    "on_hold",
    "cancelled",
];
pub const MILESTONE_STATUSES: [&str; 4] = ["upcoming", "in_progress", "completed", "missed"];
pub const DEPENDENCY_TYPES: [&str; 2] = ["finish_to_start", "blocks"];

macro_rules! text_enum {
    ($name:ident, $ts:literal, $rename:literal, $field:literal, { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
        #[serde(rename_all = $rename)]
        #[ts(rename = $ts)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &'static [&'static str] = &[$($text),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(text: &str) -> Result<Self> {
                match text {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(Error::field($field, "Choose one of the list.")),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
                Ok(self.as_str().into())
            }
        }

        impl FromSql for $name {
            fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
                Self::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
            }
        }
    };
}

text_enum!(Priority, "TaskPriority", "lowercase", "priority", {
    Low => "low",
    Medium => "medium",
    High => "high",
    Urgent => "urgent",
});

text_enum!(DefaultBillable, "DefaultBillable", "lowercase", "default_billable", {
    Yes => "yes",
    No => "no",
    Project => "project",
});

text_enum!(MilestoneStatus, "MilestoneStatus", "snake_case", "status", {
    Upcoming => "upcoming",
    InProgress => "in_progress",
    Completed => "completed",
    Missed => "missed",
});

text_enum!(DependencyType, "DependencyType", "snake_case", "dependency_type", {
    FinishToStart => "finish_to_start",
    Blocks => "blocks",
});

impl Priority {
    pub fn display(self) -> &'static str {
        match self {
            Priority::Low => "Low",
            Priority::Medium => "Medium",
            Priority::High => "High",
            Priority::Urgent => "Urgent",
        }
    }

    /// Higher sorts first.
    pub fn weight(self) -> i64 {
        match self {
            Priority::Low => 1,
            Priority::Medium => 2,
            Priority::High => 3,
            Priority::Urgent => 4,
        }
    }
}

pub fn priority_display(text: &str) -> String {
    match text {
        "low" => "Low".to_owned(),
        "medium" => "Medium".to_owned(),
        "high" => "High".to_owned(),
        "urgent" => "Urgent".to_owned(),
        other => other.to_owned(),
    }
}

pub fn priority_class(text: &str) -> String {
    match text {
        "low" | "medium" | "high" | "urgent" => format!("priority-{text}"),
        _ => "priority-medium".to_owned(),
    }
}

pub fn default_billable_label(value: DefaultBillable) -> &'static str {
    match value {
        DefaultBillable::Yes => "Yes",
        DefaultBillable::No => "No",
        DefaultBillable::Project => "As the project",
    }
}

pub fn milestone_status_display(value: MilestoneStatus) -> &'static str {
    match value {
        MilestoneStatus::Upcoming => "Upcoming",
        MilestoneStatus::InProgress => "In Progress",
        MilestoneStatus::Completed => "Completed",
        MilestoneStatus::Missed => "Missed",
    }
}

/// An active row of `kanban_columns`. `project_id` None = a column for every project.
#[derive(Debug, Clone)]
pub struct StatusColumn {
    pub project_id: Option<i64>,
    pub key: String,
    pub label: String,
    pub is_complete_state: bool,
    pub wip_limit: Option<i64>,
}

/// The columns a project shows: its own active columns, else the global ones.
fn own_columns(columns: &[StatusColumn], project_id: Option<i64>) -> Vec<&StatusColumn> {
    let mut found: Vec<&StatusColumn> = columns
        .iter()
        .filter(|c| c.project_id == project_id)
        .collect();
    if found.is_empty() && project_id.is_some() {
        found = columns.iter().filter(|c| c.project_id.is_none()).collect();
    }
    found
}

/// `KanbanColumn.get_valid_status_keys(project_id)`.
pub fn valid_statuses(columns: &[StatusColumn], project_id: i64) -> Vec<String> {
    let found = own_columns(columns, Some(project_id));
    if found.is_empty() {
        return FALLBACK_STATUSES.iter().map(|s| (*s).to_owned()).collect();
    }
    found.iter().map(|c| c.key.clone()).collect()
}

/// The status choices of a form, in order, with labels.
pub fn status_choices(columns: &[StatusColumn], project_id: Option<i64>) -> Vec<(String, String)> {
    let found = own_columns(columns, project_id);
    if found.is_empty() {
        return DEFAULT_STATUSES
            .iter()
            .map(|key| ((*key).to_owned(), status_fallback(key)))
            .collect();
    }
    found
        .iter()
        .map(|c| (c.key.clone(), c.label.clone()))
        .collect()
}

/// The column used for WIP checks: the project's column, else the global one.
pub fn column_for_status<'a>(
    columns: &'a [StatusColumn],
    project_id: i64,
    status: &str,
) -> Option<&'a StatusColumn> {
    columns
        .iter()
        .find(|c| c.project_id == Some(project_id) && c.key == status)
        .or_else(|| {
            columns
                .iter()
                .find(|c| c.project_id.is_none() && c.key == status)
        })
}

fn title_case(key: &str) -> String {
    key.split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn status_fallback(key: &str) -> String {
    match key {
        "todo" => "To Do".to_owned(),
        "in_progress" => "In Progress".to_owned(),
        "review" => "Review".to_owned(),
        "done" => "Done".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => title_case(other),
    }
}

/// A Kanban label when there is one, else the old fallback words.
pub fn status_display(columns: &[StatusColumn], project_id: i64, key: &str) -> String {
    if let Some(c) = columns
        .iter()
        .find(|c| c.project_id == Some(project_id) && c.key == key)
        .or_else(|| {
            columns
                .iter()
                .find(|c| c.project_id.is_none() && c.key == key)
        })
    {
        return c.label.clone();
    }
    status_fallback(key)
}

/// A status that has finished: no longer active, no longer overdue.
pub fn is_closed(status: &str) -> bool {
    status == "done" || status == "cancelled"
}

/// A status that marks a task as completed: `done`, or a column marked complete.
pub fn is_complete(columns: &[StatusColumn], project_id: i64, status: &str) -> bool {
    status == "done"
        || column_for_status(columns, project_id, status).is_some_and(|c| c.is_complete_state)
}

/// A status that has finished for this project: completed or cancelled.
pub fn is_closed_with(columns: &[StatusColumn], project_id: i64, status: &str) -> bool {
    status == "cancelled" || is_complete(columns, project_id, status)
}

/// Hours with two decimals, as `Task.total_hours` rounded them.
pub fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// `Task.progress_percentage`: tracked hours against the estimate, one decimal, capped at 100.
pub fn progress_percentage(actual: Dec4, estimated: Option<Dec4>) -> Result<Dec4> {
    let hundred = Dec4::from_int(100)?;
    let Some(estimated) = estimated.filter(|e| *e > Dec4::ZERO) else {
        return Ok(Dec4::ZERO);
    };
    if actual >= estimated {
        return Ok(hundred);
    }
    Ok(actual.percent_of(estimated, 1)?.min(hundred))
}

/// A whole percentage, rounded half-up: `done / total * 100`. Zero for an empty list.
pub fn whole_percent(done: i64, total: i64) -> i64 {
    if total <= 0 || done <= 0 {
        return 0;
    }
    // done * 100 / total, half-up, in whole numbers.
    (done.saturating_mul(200).saturating_add(total)) / (total.saturating_mul(2))
}

pub fn tag_list(tags: Option<&str>) -> Vec<String> {
    tags.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Comma-separated tags, trimmed and at most 500 characters; empty is `None`.
pub fn clean_tags(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let cut: String = text.chars().take(500).collect();
    let cut = cut.trim().to_owned();
    if cut.is_empty() { None } else { Some(cut) }
}

/// A hex colour such as `#3b82f6`. Empty is `None`; anything else is an error.
pub fn clean_color(raw: Option<&str>) -> Result<Option<String>> {
    let Some(text) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let bytes = text.as_bytes();
    if bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        Ok(Some(text.to_owned()))
    } else {
        Err(Error::field(
            "color",
            "Enter a color as a hex code, like #3b82f6.",
        ))
    }
}

/// The old `_parse_task_hourly_rate`: money to two decimals, at least zero, at most 9999999.99.
pub fn parse_hourly_rate(raw: Option<&str>) -> Result<Option<Dec4>> {
    let Some(text) = raw.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let bad = || Error::field("hourly_rate", "Invalid hourly rate format");
    let rate = Dec4::parse(text).map_err(|_| bad())?;
    if rate.is_negative() {
        return Err(bad());
    }
    let rounded = rate.round_to(2)?;
    if rounded > Dec4::parse("9999999.99")? {
        return Err(bad());
    }
    Ok(Some(rounded))
}

/// The old `parse_task_status_filter`: `active`/`open` means "not done or cancelled".
#[derive(Default)]
pub struct StatusFilter {
    pub status: Option<String>,
    pub statuses: Vec<String>,
    pub exclude_statuses: Vec<String>,
}

fn is_alias(part: &str) -> bool {
    part.eq_ignore_ascii_case("active") || part.eq_ignore_ascii_case("open")
}

pub fn parse_status_filter(raw: Option<&str>) -> StatusFilter {
    let empty = StatusFilter::default();
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return empty;
    };
    let parts: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let aliases: Vec<&str> = parts.iter().copied().filter(|p| is_alias(p)).collect();
    let exact: Vec<&str> = parts.iter().copied().filter(|p| !is_alias(p)).collect();
    if !aliases.is_empty() && exact.is_empty() {
        return StatusFilter {
            status: None,
            statuses: Vec::new(),
            exclude_statuses: vec!["done".to_owned(), "cancelled".to_owned()],
        };
    }
    let mut unique: Vec<String> = Vec::new();
    for value in exact {
        let owned = value.to_owned();
        if !unique.contains(&owned) {
            unique.push(owned);
        }
    }
    if unique.len() == 1 {
        StatusFilter {
            status: unique.pop(),
            statuses: Vec::new(),
            exclude_statuses: Vec::new(),
        }
    } else if unique.len() > 1 {
        StatusFilter {
            status: None,
            statuses: unique,
            exclude_statuses: Vec::new(),
        }
    } else {
        empty
    }
}

/// The first four letters of a project name, as `Project.code_display` fell back.
pub fn project_code(code: Option<&str>, name: &str) -> String {
    if let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) {
        return code.to_owned();
    }
    name.chars()
        .filter(|c| !c.is_whitespace())
        .take(4)
        .collect::<String>()
        .to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_percentages_round_as_before() {
        assert_eq!(
            progress_percentage(Dec4::parse("3.5").unwrap(), Some(Dec4::parse("4").unwrap()))
                .unwrap(),
            Dec4::parse("87.5").unwrap()
        );
        assert_eq!(
            progress_percentage(Dec4::parse("9").unwrap(), Some(Dec4::parse("4").unwrap()))
                .unwrap(),
            Dec4::parse("100").unwrap()
        );
        assert_eq!(
            progress_percentage(Dec4::parse("9").unwrap(), None).unwrap(),
            Dec4::ZERO
        );
        assert_eq!(whole_percent(1, 3), 33);
        assert_eq!(whole_percent(1, 2), 50);
        assert_eq!(whole_percent(0, 0), 0);
        assert_eq!(hours(5400).unwrap(), Dec4::parse("1.5").unwrap());
    }

    #[test]
    fn status_filter_understands_aliases_and_lists() {
        let active = parse_status_filter(Some("active"));
        assert!(active.status.is_none());
        assert_eq!(active.exclude_statuses, ["done", "cancelled"]);
        let one = parse_status_filter(Some("review"));
        assert_eq!(one.status.as_deref(), Some("review"));
        let two = parse_status_filter(Some("todo, review"));
        assert_eq!(two.statuses, ["todo", "review"]);
        assert!(parse_status_filter(None).status.is_none());
    }

    #[test]
    fn a_rate_is_money_to_two_decimals() {
        assert_eq!(
            parse_hourly_rate(Some(" 12.345 ")).unwrap(),
            Some(Dec4::parse("12.35").unwrap())
        );
        assert_eq!(parse_hourly_rate(Some("0")).unwrap(), Some(Dec4::ZERO));
        assert_eq!(parse_hourly_rate(Some("")).unwrap(), None);
        assert!(parse_hourly_rate(Some("-1")).is_err());
        assert!(parse_hourly_rate(Some("lots")).is_err());
    }

    #[test]
    fn colors_and_tags_are_cleaned() {
        assert_eq!(
            clean_color(Some(" #3b82f6 ")).unwrap(),
            Some("#3b82f6".to_owned())
        );
        assert_eq!(clean_color(Some("")).unwrap(), None);
        assert!(clean_color(Some("blue")).is_err());
        assert_eq!(
            clean_tags(Some(" bug, frontend , ")),
            Some("bug, frontend ,".to_owned())
        );
        assert_eq!(clean_tags(Some("  ")), None);
        assert_eq!(tag_list(Some("a, b,, c")), ["a", "b", "c"]);
    }
}
