//! Rules of the custom report builder, saved report views and public share links
//! (old `app/routes/custom_reports.py`, `app/services/custom_report_service.py`,
//! `app/services/shared_report_service.py`, `app/models/shared_report_link.py`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::{Date, Error, Instant, Result, auth};

/// The most rows any report returns (old `REPORT_DATA_LIMIT`).
pub const REPORT_DATA_LIMIT: i64 = 2000;
/// The most rows of the older configuration service (old `REPORT_QUERY_LIMIT`).
pub const REPORT_QUERY_LIMIT: i64 = 2000;
/// The default period of a report: the last 30 days, today included at the end.
pub const DEFAULT_DAYS: i64 = 30;

/// The saved report scopes of the builder form.
pub const REPORT_SCOPES: [&str; 3] = ["private", "team", "public"];
/// The link expiry choices of the share form.
pub const SHARE_EXPIRIES: [&str; 3] = ["7d", "30d", "never"];
/// The grouping choices of the older configuration service.
pub const GROUP_BY: [&str; 3] = ["project", "user", "date"];
/// The columns of the builder form that are not plain time entry columns.
pub const SPECIAL_COLUMNS: [&str; 2] = ["project_name", "user_name"];
/// The components the builder can put on its canvas.
pub const COMPONENTS: [&str; 5] = ["table", "chart", "chart-doughnut", "chart-bar", "summary"];
/// The report types of the older configuration service.
pub const REPORT_TYPES: [&str; 5] = ["time", "project", "invoice", "expense", "combined"];

#[derive(Debug, Clone, Serialize, TS)]
pub struct DataSource {
    pub id: String,
    pub name: String,
    pub icon: String,
}

/// The data sources the builder screen offers (old `report_builder` list).
pub fn data_sources() -> Vec<DataSource> {
    let mut out = Vec::new();
    for (id, name, icon) in [
        ("time_entries", "Time Entries", "clock"),
        ("projects", "Projects", "folder"),
        ("tasks", "Tasks", "tasks"),
        ("invoices", "Invoices", "file-invoice"),
        ("expenses", "Expenses", "receipt"),
    ] {
        out.push(DataSource {
            id: id.to_owned(),
            name: name.to_owned(),
            icon: icon.to_owned(),
        });
    }
    out
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ComponentChoice {
    pub id: String,
    pub name: String,
}

/// The canvas components of the builder.
pub fn components() -> Vec<ComponentChoice> {
    let mut out = Vec::new();
    for (id, name) in [
        ("table", "Table"),
        ("chart", "Chart"),
        ("chart-doughnut", "Doughnut Chart"),
        ("chart-bar", "Bar Chart"),
        ("summary", "Summary"),
    ] {
        out.push(ComponentChoice {
            id: id.to_owned(),
            name: name.to_owned(),
        });
    }
    out
}

/// The config of a view: a JSON object, else a 400.
pub fn config_object(
    value: &serde_json::Value,
) -> Result<&serde_json::Map<String, serde_json::Value>> {
    value
        .as_object()
        .ok_or_else(|| Error::field("config", "Config must be a dictionary"))
}

/// The scope of a saved view, checked.
pub fn scope_arg(scope: Option<&str>) -> Result<String> {
    let scope = scope.unwrap_or("private").trim();
    if REPORT_SCOPES.contains(&scope) {
        Ok(scope.to_owned())
    } else {
        Err(Error::field("scope", "Choose private, team or public."))
    }
}

/// The name of a saved view, trimmed; empty is a 400.
pub fn view_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::field("name", "Report name is required"))
    } else {
        Ok(name.to_owned())
    }
}

/// `YYYY-MM-DD` as a date, or the default when empty or wrong (the old program fell back).
pub fn date_or(value: Option<&serde_json::Value>, default: Date) -> Date {
    value
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| s.len() == 10)
        .and_then(|s| Date::parse(s).ok())
        .unwrap_or(default)
}

/// The date range of a report: `filters.start_date` and `filters.end_date`, else the last 30 days.
/// An end before the start is moved to the start, as the old program adjusted it.
pub fn report_range(filters: &serde_json::Value, today: Date) -> (Date, Date) {
    let default_start = today.add_days(-DEFAULT_DAYS);
    let start = date_or(filters.get("start_date"), default_start);
    let end = date_or(filters.get("end_date"), today);
    if end < start {
        (start, start)
    } else {
        (start, end)
    }
}

/// A `project_id` or `user_id` filter given as a number or a text string.
pub fn id_filter(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// A truthy flag given as a bool or the old form checkbox text.
pub fn flag(value: Option<&serde_json::Value>) -> bool {
    match value {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(serde_json::Value::String(s)) => {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        }
        _ => false,
    }
}

/// The `custom_field_filter` of a config: field name -> wanted value, trimmed.
pub fn custom_field_filter(filters: &serde_json::Value) -> Vec<(String, String)> {
    let Some(map) = filters
        .get("custom_field_filter")
        .and_then(|v| v.as_object())
    else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(k, v)| {
            let wanted = match v {
                serde_json::Value::String(s) => s.trim().to_owned(),
                serde_json::Value::Null => return None,
                other => other.to_string(),
            };
            if wanted.is_empty() {
                None
            } else {
                Some((k.clone(), wanted))
            }
        })
        .collect()
}

/// The old compare: text in capitals, trimmed.
pub fn same_text(a: &str, b: &str) -> bool {
    a.trim().to_uppercase() == b.trim().to_uppercase()
}

/// The unique values of a custom field across clients, sorted (old `get_custom_field_values`).
pub fn unique_custom_values(client_fields: &[serde_json::Value], field_name: &str) -> Vec<String> {
    let mut values: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for fields in client_fields {
        if let Some(value) = fields.get(field_name) {
            let text = match value {
                serde_json::Value::String(s) => s.trim().to_owned(),
                serde_json::Value::Null => String::new(),
                other => other.to_string(),
            };
            if !text.is_empty() {
                values.insert(text);
            }
        }
    }
    values.into_iter().collect()
}

/// The custom field keys that active clients use, sorted (old builder page).
pub fn custom_field_keys(client_fields: &[serde_json::Value]) -> Vec<String> {
    let mut keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for fields in client_fields {
        if let Some(map) = fields.as_object() {
            keys.extend(map.keys().cloned());
        }
    }
    keys.into_iter().collect()
}

// ---------------------------------------------------------------------------------------------
// The older configuration service (app/services/custom_report_service.py)
// ---------------------------------------------------------------------------------------------

/// One time entry row as the configuration service sees it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TimeRow {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: String,
    pub start_time: String,
    pub end_time: Option<String>,
    pub duration_seconds: i64,
    pub notes: Option<String>,
    pub tags: Option<String>,
    pub billable: bool,
    pub paid: bool,
    pub project_name: Option<String>,
    pub user_name: Option<String>,
}

impl TimeRow {
    /// Old `duration_hours`: seconds / 3600, two decimals.
    pub fn duration_hours(&self) -> twb_core::Result<twb_core::Dec4> {
        twb_core::Dec4::hours_from_seconds(self.duration_seconds.max(0))?.round_to(2)
    }
}

/// Old `_apply_groupings`: the entries by the grouping keys joined with `|`.
pub fn apply_groupings(
    entries: &[TimeRow],
    groupings: &[String],
) -> std::collections::BTreeMap<String, Vec<TimeRow>> {
    let mut grouped: std::collections::BTreeMap<String, Vec<TimeRow>> =
        std::collections::BTreeMap::new();
    if groupings.is_empty() {
        grouped.insert("ungrouped".to_owned(), entries.to_vec());
        return grouped;
    }
    for entry in entries {
        let mut parts = Vec::new();
        for group_by in groupings {
            match group_by.as_str() {
                "project" => {
                    parts.push(entry.project_id.map(|v| v.to_string()).unwrap_or_default())
                }
                "user" => parts.push(entry.user_id.to_string()),
                "date" => parts.push(entry.work_date.clone()),
                _ => {}
            }
        }
        let key = if parts.is_empty() {
            "ungrouped".to_owned()
        } else {
            parts.join("|")
        };
        grouped.entry(key).or_default().push(entry.clone());
    }
    grouped
}

/// Old `_format_columns`: keep only the chosen columns of the rows.
pub fn format_columns(
    grouped: &std::collections::BTreeMap<String, Vec<TimeRow>>,
    columns: &[String],
) -> Vec<serde_json::Value> {
    let mut formatted = Vec::new();
    for entries in grouped.values() {
        for entry in entries {
            let mut row = serde_json::Map::new();
            for col in columns {
                if let Some(value) = column_value(entry, col) {
                    row.insert(col.clone(), value);
                }
            }
            formatted.push(serde_json::Value::Object(row));
        }
    }
    formatted
}

fn column_value(entry: &TimeRow, col: &str) -> Option<serde_json::Value> {
    let value = match col {
        "id" => serde_json::json!(entry.id),
        "user_id" => serde_json::json!(entry.user_id),
        "project_id" => serde_json::json!(entry.project_id),
        "task_id" => serde_json::json!(entry.task_id),
        "work_date" => serde_json::json!(entry.work_date),
        "start_time" => serde_json::json!(entry.start_time),
        "end_time" => serde_json::json!(entry.end_time),
        "duration_seconds" => serde_json::json!(entry.duration_seconds),
        "duration_hours" => serde_json::json!(entry.duration_hours().ok()?),
        "notes" => serde_json::json!(entry.notes),
        "tags" => serde_json::json!(entry.tags),
        "billable" => serde_json::json!(entry.billable),
        "paid" => serde_json::json!(entry.paid),
        "project_name" => serde_json::json!(entry.project_name),
        "user_name" => serde_json::json!(entry.user_name),
        _ => return None,
    };
    Some(value)
}

/// Old `_calculate_summary`: entries, total and billable hours.
pub fn calculate_summary(entries: &[TimeRow]) -> twb_core::Result<serde_json::Value> {
    use twb_core::Dec4;
    let mut total_seconds = 0i64;
    let mut billable_seconds = 0i64;
    for entry in entries {
        if entry.end_time.is_some() {
            total_seconds += entry.duration_seconds.max(0);
            if entry.billable {
                billable_seconds += entry.duration_seconds.max(0);
            }
        }
    }
    let total = Dec4::hours_from_seconds(total_seconds)?.round_to(2)?;
    let billable = Dec4::hours_from_seconds(billable_seconds)?.round_to(2)?;
    let non_billable = total.sub(billable)?.round_to(2)?;
    Ok(serde_json::json!({
        "total_entries": entries.len(),
        "total_hours": total,
        "billable_hours": billable,
        "non_billable_hours": non_billable,
    }))
}

/// Columns and groupings read from a `builder_config` JSON object.
pub fn string_list(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Share links (old app/models/shared_report_link.py and shared_report_service.py)
// ---------------------------------------------------------------------------------------------

/// A public share link row.
#[derive(Debug, Clone)]
pub struct SharedLink {
    pub id: i64,
    pub token: String,
    pub saved_view_id: i64,
    pub report_name: Option<String>,
    pub report_config_snapshot: String,
    pub created_by_id: i64,
    pub expires_at: Option<Instant>,
    pub password_hash: Option<String>,
    pub view_count: i64,
    pub last_accessed_at: Option<Instant>,
    pub is_active: bool,
    pub created_at: Instant,
}

impl SharedLink {
    pub fn requires_password(&self) -> bool {
        self.password_hash.as_deref().is_some_and(|h| !h.is_empty())
    }

    /// A link without a password takes any password; a link with one needs the right one.
    pub fn check_password(&self, password: Option<&str>) -> bool {
        if !self.requires_password() {
            return true;
        }
        match password {
            Some(text) if !text.is_empty() => {
                auth::verify_password(text, self.password_hash.as_deref())
            }
            _ => false,
        }
    }

    pub fn is_expired(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|at| now >= at)
    }

    pub fn is_accessible(&self, now: Instant) -> bool {
        self.is_active && !self.is_expired(now)
    }

    /// The saved configuration. A broken text gives an empty object.
    pub fn get_config(&self) -> serde_json::Value {
        serde_json::from_str(&self.report_config_snapshot).unwrap_or_else(|_| serde_json::json!({}))
    }

    pub fn record_access(&mut self, now: Instant) {
        self.view_count += 1;
        self.last_accessed_at = Some(now);
    }
}

/// Why a token does not open a report, as the old `resolve_token` said it.
pub fn resolve_error(link: Option<&SharedLink>, now: Instant) -> Option<&'static str> {
    match link {
        None => Some("Link not found"),
        Some(l) if !l.is_active => Some("Link has been revoked"),
        Some(l) if l.is_expired(now) => Some("Link has expired"),
        Some(_) => None,
    }
}

/// Hash a password for a share link. An empty password removes it.
pub fn password_hash(password: Option<&str>) -> Result<Option<String>> {
    match password.map(str::trim).filter(|p| !p.is_empty()) {
        None => Ok(None),
        Some(text) => Ok(Some(auth::hash_password(text)?)),
    }
}

/// The old expiry choices of a share link, in days.
pub fn expiry_days(choice: Option<&str>) -> Result<Option<i64>> {
    match choice
        .unwrap_or("never")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "7d" => Ok(Some(7)),
        "30d" => Ok(Some(30)),
        "never" | "" => Ok(None),
        _ => Err(Error::field("expiry", "Invalid expiry option")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        id: i64,
        project: Option<i64>,
        user: i64,
        day: &str,
        seconds: i64,
        billable: bool,
    ) -> TimeRow {
        TimeRow {
            id,
            user_id: user,
            project_id: project,
            work_date: day.to_owned(),
            start_time: format!("{day}T09:00:00Z"),
            end_time: Some(format!("{day}T10:00:00Z")),
            duration_seconds: seconds,
            billable,
            ..TimeRow::default()
        }
    }

    #[test]
    fn groupings_join_the_keys_and_keep_every_entry() {
        let entries = vec![
            row(1, Some(10), 1, "2026-03-02", 3600, true),
            row(2, Some(10), 1, "2026-03-02", 1800, false),
            row(3, Some(10), 2, "2026-03-02", 900, true),
        ];
        let grouped = apply_groupings(&entries, &["project".into(), "date".into()]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped["10|2026-03-02"].len(), 3);
        let by_user = apply_groupings(&entries, &["user".into()]);
        assert_eq!(by_user["1"].len(), 2);
        assert_eq!(by_user["2"].len(), 1);
        let none = apply_groupings(&entries, &[]);
        assert_eq!(none["ungrouped"].len(), 3);
    }

    #[test]
    fn columns_keep_only_the_chosen_fields() {
        let mut entry = row(1, Some(10), 1, "2026-03-02", 3600, true);
        entry.project_name = Some("Website".into());
        entry.user_name = Some("Ann".into());
        let grouped = apply_groupings(&[entry], &[]);
        let rows = format_columns(
            &grouped,
            &[
                "project_name".into(),
                "user_name".into(),
                "duration_hours".into(),
            ],
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["project_name"], "Website");
        assert_eq!(rows[0]["user_name"], "Ann");
        assert_eq!(rows[0]["duration_hours"], serde_json::json!(1));
        assert!(rows[0].get("notes").is_none());
    }

    #[test]
    fn the_summary_splits_billable_and_non_billable_hours() {
        let entries = vec![
            row(1, Some(1), 1, "2026-03-02", 5400, true),
            row(2, Some(1), 1, "2026-03-02", 1800, false),
            row(3, None, 1, "2026-03-03", 3600, true),
        ];
        let summary = calculate_summary(&entries).unwrap();
        assert_eq!(summary["total_entries"], 3);
        assert_eq!(summary["total_hours"], serde_json::json!(3));
        assert_eq!(summary["billable_hours"], serde_json::json!(2.5));
        assert_eq!(summary["non_billable_hours"], serde_json::json!(0.5));
    }

    #[test]
    fn custom_field_values_are_trimmed_unique_and_sorted() {
        let fields = vec![
            serde_json::json!({"salesman": " MM ", "region": "north"}),
            serde_json::json!({"salesman": "PB"}),
            serde_json::json!({"salesman": "MM"}),
            serde_json::json!({"salesman": null}),
        ];
        assert_eq!(unique_custom_values(&fields, "salesman"), vec!["MM", "PB"]);
        assert_eq!(custom_field_keys(&fields), vec!["region", "salesman"]);
        assert!(same_text(" mm", "MM "));
    }

    #[test]
    fn the_report_range_defaults_to_the_last_thirty_days() {
        let today = Date::parse("2026-03-04").unwrap();
        let (start, end) = report_range(&serde_json::json!({}), today);
        assert_eq!(start, Date::parse("2026-02-02").unwrap());
        assert_eq!(end, today);
        let (start, end) = report_range(
            &serde_json::json!({"start_date": "2026-03-04", "end_date": "2026-03-01"}),
            today,
        );
        assert_eq!(end, start);
        // A bad date falls back to the default.
        let (start, _) = report_range(&serde_json::json!({"start_date": "nonsense"}), today);
        assert_eq!(start, Date::parse("2026-02-02").unwrap());
    }

    #[test]
    fn a_share_link_checks_password_expiry_and_revocation() {
        let now = Instant::parse("2026-03-04T10:00:00Z").unwrap();
        let mut link = SharedLink {
            id: 1,
            token: "abc".into(),
            saved_view_id: 2,
            report_name: Some("Monthly".into()),
            report_config_snapshot: r#"{"report":"time"}"#.into(),
            created_by_id: 1,
            expires_at: Some(now.add_seconds(60)),
            password_hash: password_hash(Some("open-sesame")).unwrap(),
            view_count: 0,
            last_accessed_at: None,
            is_active: true,
            created_at: now,
        };
        assert!(link.requires_password());
        assert!(link.check_password(Some("open-sesame")));
        assert!(!link.check_password(Some("wrong")));
        assert!(!link.check_password(None));
        assert!(link.is_accessible(now));
        assert!(link.is_expired(now.add_seconds(60)));
        assert!(!link.is_accessible(now.add_seconds(60)));
        assert_eq!(
            resolve_error(Some(&link), now.add_seconds(60)),
            Some("Link has expired")
        );
        link.is_active = false;
        assert_eq!(
            resolve_error(Some(&link), now),
            Some("Link has been revoked")
        );
        assert_eq!(resolve_error(None, now), Some("Link not found"));
        link.record_access(now);
        assert_eq!(link.view_count, 1);
        assert_eq!(link.last_accessed_at, Some(now));
        assert_eq!(link.get_config(), serde_json::json!({"report": "time"}));
        assert_eq!(expiry_days(Some("7d")).unwrap(), Some(7));
        assert_eq!(expiry_days(Some("30d")).unwrap(), Some(30));
        assert_eq!(expiry_days(None).unwrap(), None);
        assert!(expiry_days(Some("1y")).is_err());
    }
}
