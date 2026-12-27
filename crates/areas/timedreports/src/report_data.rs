//! The report data that a scheduled email carries. The reports themselves come from
//! `twb_reports`; the old custom-builder sources (projects, expenses, invoices) read their
//! tables with SQL, as the old `custom_reports.generate_report_data` did. Amounts are put in
//! only when the owner of the schedule may see prices at the moment of sending.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use twb_core::rusqlite::{params, params_from_iter};
use twb_core::{Date, Dec4, Error, Reader, Result, User};

use crate::rules;

/// The rows and summary of one mail. Price fields are left out when the owner may not see prices.
pub struct ReportData {
    pub summary: Map<String, Value>,
    pub data: Vec<Map<String, Value>>,
    pub truncated: bool,
    pub limit: usize,
}

const LIMIT: usize = 2000;

fn row(pairs: Vec<(&str, Value)>) -> Map<String, Value> {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_owned(), value);
    }
    map
}

fn text_value(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => Some(s.trim().to_owned()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

fn parse_date_or(text: Option<&str>, fallback: Date) -> Date {
    text.and_then(rules::parse_date_loose).unwrap_or(fallback)
}

struct Dates {
    start: Date,
    end: Date,
}

fn dates_of(filters: &Map<String, Value>, today: Date) -> Dates {
    let fallback_start = today.add_days(-30);
    let mut start = parse_date_or(
        filters.get("start_date").and_then(Value::as_str),
        fallback_start,
    );
    let mut end = parse_date_or(filters.get("end_date").and_then(Value::as_str), today);
    if end < start {
        end = start;
    }
    if start > end {
        start = end;
    }
    Dates { start, end }
}

/// The report sources that every report reader may see only with `view_all_reports` (or as an
/// administrator), as the direct API doors require.
fn require_all_reports(user: &User) -> Result<()> {
    if user.is_admin || user.can("view_all_reports") {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

/// The owner id and project id of each entry, to filter a report by them by id, not by name.
fn entry_owner_project(r: &Reader, ids: &[i64]) -> Result<BTreeMap<i64, (i64, Option<i64>)>> {
    let mut out = BTreeMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql =
        format!("SELECT id, user_id, project_id FROM time_entries WHERE id IN ({placeholders})");
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(ids.iter()), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            (x.get::<_, i64>(1)?, x.get::<_, Option<i64>>(2)?),
        ))
    })?;
    for row in rows {
        let (id, pair) = row?;
        out.insert(id, pair);
    }
    Ok(out)
}

fn client_custom_fields(r: &Reader) -> Result<BTreeMap<i64, Value>> {
    let mut q =
        r.prepare("SELECT id, custom_fields FROM clients WHERE custom_fields IS NOT NULL")?;
    let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
    let mut out = BTreeMap::new();
    for item in rows {
        let (id, text) = item?;
        if let Ok(value) = serde_json::from_str::<Value>(&text)
            && value.is_object()
        {
            out.insert(id, value);
        }
    }
    Ok(out)
}

fn client_field(fields: &BTreeMap<i64, Value>, client_id: Option<i64>, name: &str) -> String {
    let Some(id) = client_id else {
        return String::new();
    };
    let Some(value) = fields.get(&id).and_then(|map| map.get(name)) else {
        return String::new();
    };
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn matches_custom_filter(
    fields: &BTreeMap<i64, Value>,
    client_id: Option<i64>,
    filter: &Map<String, Value>,
) -> bool {
    let Some(id) = client_id else {
        return false;
    };
    let Some(map) = fields.get(&id) else {
        return false;
    };
    for (name, expected) in filter {
        let Some(actual) = map.get(name) else {
            return false;
        };
        let actual = match actual {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let expected = match expected {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if actual.trim().to_uppercase() != expected.trim().to_uppercase() {
            return false;
        }
    }
    true
}

fn time_entry_rows(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    let fields = client_custom_fields(r)?;
    let custom_filter = filters
        .get("custom_field_filter")
        .and_then(Value::as_object)
        .cloned()
        .filter(|m| !m.is_empty());
    let unpaid_only = rules::flag(filters.get("unpaid_only"));
    let client_id = rules::number_of(filters.get("client_id"));
    let project_id = rules::number_of(filters.get("project_id"));
    let user_id = rules::number_of(filters.get("user_id"));

    if unpaid_only {
        let report = twb_reports::pages::unpaid_hours_report(
            r,
            owner,
            &twb_reports::pages::UnpaidFilters {
                start: date.start,
                end: date.end,
                client_id,
            },
        )?;
        let can_view_all = twb_reports::store::can_view_all(owner);
        let effective_user = if can_view_all { user_id } else { None };
        let entry_ids: Vec<i64> = report
            .client_data
            .iter()
            .flat_map(|client| client.entries.iter().map(|entry| entry.id))
            .collect();
        let owners = entry_owner_project(r, &entry_ids)?;
        let mut data = Vec::new();
        let mut total_hours = Dec4::ZERO;
        for client in &report.client_data {
            if let Some(filter) = &custom_filter
                && !matches_custom_filter(&fields, Some(client.client_id), filter)
            {
                continue;
            }
            let salesman = client_field(&fields, Some(client.client_id), "salesman");
            for entry in &client.entries {
                if let Some(uid) = effective_user
                    && owners.get(&entry.id).is_none_or(|(owner, _)| *owner != uid)
                {
                    continue;
                }
                if let Some(pid) = project_id
                    && owners
                        .get(&entry.id)
                        .is_none_or(|(_, project)| *project != Some(pid))
                {
                    continue;
                }
                total_hours = total_hours.add(entry.hours)?;
                data.push(row(vec![
                    ("id", json!(entry.id)),
                    ("date", json!(entry.work_date.to_string())),
                    ("project", json!(entry.project_name)),
                    ("client", json!(client.client_name)),
                    ("salesman", json!(salesman)),
                    ("user", json!(entry.user_name)),
                    ("duration", json!(entry.hours)),
                    ("notes", json!(entry.notes.clone().unwrap_or_default())),
                    ("billable", json!(true)),
                    ("paid", json!(false)),
                ]));
            }
        }
        let summary = row(vec![
            ("total_entries", json!(data.len())),
            ("total_hours", json!(total_hours.round_to(2)?)),
            ("unpaid_only", json!(true)),
        ]);
        return Ok(ReportData {
            summary,
            data,
            truncated: false,
            limit: LIMIT,
        });
    }

    let all_time = twb_reports::store::can_view_all(owner);
    let effective_user = if all_time { user_id } else { Some(owner.id) };
    let (rows, _seconds) = twb_reports::pages::time_entries_all(
        r,
        owner,
        &twb_reports::pages::TimeEntriesFilters {
            start: date.start,
            end: date.end,
            user_id: effective_user,
            project_id,
            client_id,
            task_id: None,
            billed: "all".to_owned(),
            billable: None,
            source: None,
            tags: Vec::new(),
        },
    )?;
    let mut data = Vec::new();
    let mut total = Dec4::ZERO;
    let mut truncated = false;
    for entry in rows {
        if entry.end_time.is_none() {
            continue;
        }
        if let Some(filter) = &custom_filter
            && !matches_custom_filter(&fields, entry.client_id, filter)
        {
            continue;
        }
        if data.len() >= LIMIT {
            truncated = true;
            break;
        }
        total = total.add(entry.hours)?;
        let salesman = client_field(&fields, entry.client_id, "salesman");
        data.push(row(vec![
            ("id", json!(entry.id)),
            ("date", json!(entry.work_date.to_string())),
            (
                "project",
                json!(
                    entry
                        .project_name
                        .unwrap_or_else(|| "No project".to_owned())
                ),
            ),
            (
                "client",
                json!(entry.client_name.unwrap_or_else(|| "Unknown".to_owned())),
            ),
            ("salesman", json!(salesman)),
            ("user", json!(entry.user_name)),
            ("duration", json!(entry.hours)),
            ("notes", json!(entry.notes.unwrap_or_default())),
            ("billable", json!(entry.billable)),
            ("paid", json!(entry.paid)),
        ]));
    }
    let summary = row(vec![
        ("total_entries", json!(data.len())),
        ("total_hours", json!(total.round_to(2)?)),
        ("unpaid_only", json!(false)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated,
        limit: LIMIT,
    })
}

fn old_projects(r: &Reader, filters: &Map<String, Value>) -> Result<ReportData> {
    let mut sql = String::from(
        "SELECT p.id, p.name, coalesce(c.name, ''), p.status,
                coalesce((SELECT sum(t.duration_seconds) FROM time_entries t
                          WHERE t.project_id = p.id AND t.end_time IS NOT NULL), 0)
         FROM projects p LEFT JOIN clients c ON c.id = p.client_id",
    );
    let status = text_value(filters.get("status"));
    let mut values = Vec::new();
    if let Some(status) = status.filter(|s| !s.is_empty()) {
        sql.push_str(" WHERE p.status = ?");
        values.push(twb_core::rusqlite::types::Value::Text(status));
    }
    sql.push_str(" ORDER BY p.id LIMIT ?");
    values.push(twb_core::rusqlite::types::Value::Integer(LIMIT as i64));
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, String>(2)?,
            x.get::<_, String>(3)?,
            x.get::<_, i64>(4)?,
        ))
    })?;
    let mut data = Vec::new();
    for item in rows {
        let (id, name, client, status, seconds) = item?;
        let hours = Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)?;
        data.push(row(vec![
            ("id", json!(id)),
            ("name", json!(name)),
            ("client", json!(client)),
            ("status", json!(status)),
            ("total_hours", json!(hours)),
        ]));
    }
    let count = data.len();
    Ok(ReportData {
        summary: row(vec![("total_projects", json!(count))]),
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn old_expenses(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
    show_money: bool,
) -> Result<ReportData> {
    let mut cond = String::from("e.expense_date BETWEEN ? AND ?");
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(date.start.to_string()),
        twb_core::rusqlite::types::Value::Text(date.end.to_string()),
    ];
    if !owner.is_admin {
        cond.push_str(" AND e.user_id = ?");
        values.push(twb_core::rusqlite::types::Value::Integer(owner.id));
    }
    if let Some(pid) = rules::number_of(filters.get("project_id")) {
        cond.push_str(" AND e.project_id = ?");
        values.push(twb_core::rusqlite::types::Value::Integer(pid));
    }
    values.push(twb_core::rusqlite::types::Value::Integer(LIMIT as i64));
    let sql = format!(
        "SELECT e.id, e.expense_date, e.title, e.category, e.status, e.billable, e.vendor, e.notes,
                coalesce(p.name, ''), coalesce(c.name, ''), coalesce(u.username, ''),
                e.amount, e.tax_amount, e.currency_code
         FROM expenses e
         LEFT JOIN projects p ON p.id = e.project_id
         LEFT JOIN clients c ON c.id = e.client_id
         LEFT JOIN users u ON u.id = e.user_id
         WHERE {cond} ORDER BY e.expense_date DESC, e.id DESC LIMIT ?{}",
        values.len()
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, String>(2)?,
                x.get::<_, String>(3)?,
                x.get::<_, String>(4)?,
                x.get::<_, bool>(5)?,
                x.get::<_, Option<String>>(6)?.unwrap_or_default(),
                x.get::<_, Option<String>>(7)?.unwrap_or_default(),
                x.get::<_, String>(8)?,
                x.get::<_, String>(9)?,
                x.get::<_, String>(10)?,
                x.get::<_, Dec4>(11)?,
                x.get::<_, Option<Dec4>>(12)?.unwrap_or(Dec4::ZERO),
                x.get::<_, String>(13)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    // Amounts go into the mail only when the person who gets it may see prices now.
    let mut data = Vec::with_capacity(rows.len());
    let mut total_amount = Dec4::ZERO;
    for (
        id,
        day,
        title,
        category,
        status,
        billable,
        vendor,
        notes,
        project,
        client,
        user,
        amount,
        tax,
        currency,
    ) in rows
    {
        let total = amount.add(tax)?;
        if show_money {
            total_amount = total_amount.add(total)?;
        }
        let mut fields: Vec<(&str, Value)> = vec![
            ("id", json!(id)),
            ("date", json!(day)),
            ("title", json!(title)),
            ("category", json!(category)),
        ];
        if show_money {
            fields.push(("amount", json!(amount)));
            fields.push(("total_amount", json!(total)));
        }
        fields.push(("currency_code", json!(currency)));
        fields.extend([
            ("status", json!(status)),
            ("project", json!(project)),
            ("client", json!(client)),
            ("user", json!(user)),
            ("billable", json!(billable)),
            ("vendor", json!(vendor)),
            ("notes", json!(notes)),
        ]);
        data.push(row(fields));
    }
    let count = data.len();
    let mut summary = vec![("total_expenses", json!(count))];
    if show_money {
        summary.push(("total_amount", json!(total_amount.round_to(2)?)));
    }
    Ok(ReportData {
        summary: row(summary),
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn old_invoices(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
    show_money: bool,
) -> Result<ReportData> {
    let mut cond = String::from("i.issue_date BETWEEN ? AND ?");
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(date.start.to_string()),
        twb_core::rusqlite::types::Value::Text(date.end.to_string()),
    ];
    if !owner.is_admin {
        cond.push_str(" AND i.created_by = ?");
        values.push(twb_core::rusqlite::types::Value::Integer(owner.id));
    }
    if let Some(pid) = rules::number_of(filters.get("project_id")) {
        cond.push_str(" AND i.project_id = ?");
        values.push(twb_core::rusqlite::types::Value::Integer(pid));
    }
    if let Some(cid) = rules::number_of(filters.get("client_id")) {
        cond.push_str(" AND i.client_id = ?");
        values.push(twb_core::rusqlite::types::Value::Integer(cid));
    }
    values.push(twb_core::rusqlite::types::Value::Integer(LIMIT as i64));
    let sql = format!(
        "SELECT i.id, i.invoice_number, i.issue_date, i.due_date,
                coalesce(c.name, i.client_name), i.status, i.payment_status, i.currency_code,
                coalesce(p.name, ''), i.total_amount
         FROM invoices i
         LEFT JOIN clients c ON c.id = i.client_id
         LEFT JOIN projects p ON p.id = i.project_id
         WHERE {cond} ORDER BY i.issue_date DESC, i.id DESC LIMIT ?{}",
        values.len()
    );
    let mut q = r.prepare(&sql)?;
    let rows = q
        .query_map(params_from_iter(values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, String>(2)?,
                x.get::<_, String>(3)?,
                x.get::<_, String>(4)?,
                x.get::<_, String>(5)?,
                x.get::<_, String>(6)?,
                x.get::<_, String>(7)?,
                x.get::<_, String>(8)?,
                x.get::<_, Dec4>(9)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    // Amounts go into the mail only when the person who gets it may see prices now.
    let mut data = Vec::with_capacity(rows.len());
    let mut total_amount = Dec4::ZERO;
    for (
        id,
        invoice_number,
        issue_date,
        due_date,
        client_name,
        status,
        payment_status,
        currency,
        project,
        amount,
    ) in rows
    {
        if show_money {
            total_amount = total_amount.add(amount)?;
        }
        let mut fields: Vec<(&str, Value)> = vec![
            ("id", json!(id)),
            ("invoice_number", json!(invoice_number)),
            ("issue_date", json!(issue_date)),
            ("due_date", json!(due_date)),
            ("client_name", json!(client_name)),
            ("status", json!(status)),
        ];
        if show_money {
            fields.push(("total_amount", json!(amount)));
        }
        fields.extend([
            ("currency_code", json!(currency)),
            ("project", json!(project)),
            ("is_paid", json!(payment_status == "fully_paid")),
        ]);
        data.push(row(fields));
    }
    let count = data.len();
    let mut summary = vec![("total_invoices", json!(count))];
    if show_money {
        summary.push(("total_amount", json!(total_amount.round_to(2)?)));
    }
    Ok(ReportData {
        summary: row(summary),
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_time(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    let all = twb_reports::store::can_view_all(owner);
    let user_id = rules::number_of(filters.get("user_id"));
    let group_by = text_value(filters.get("group_by"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "client".to_owned());
    let report = twb_reports::store::time_report(
        r,
        owner,
        &twb_reports::store::TimeFilters {
            start: date.start,
            end: date.end,
            client_id: rules::number_of(filters.get("client_id")),
            project_id: rules::number_of(filters.get("project_id")),
            task_id: rules::number_of(filters.get("task_id")),
            user_id: if all { user_id } else { Some(owner.id) },
            group_by,
        },
    )?;
    let data = report
        .rows
        .iter()
        .map(|item| {
            row(vec![
                ("name", json!(item.name)),
                ("currency", json!(item.currency)),
                ("total_hours", json!(item.total_hours)),
                ("billable_hours", json!(item.billable_hours)),
                ("non_billable_hours", json!(item.non_billable_hours)),
                ("entry_count", json!(item.entry_count)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("total_entries", json!(report.entry_count)),
        ("total_hours", json!(report.total_hours)),
        ("billable_hours", json!(report.billable_hours)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_project(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    let all = twb_reports::store::can_view_all(owner);
    let user_id = rules::number_of(filters.get("user_id"));
    let report = twb_reports::pages::project_report(
        r,
        owner,
        &twb_reports::pages::ProjectFilters {
            start: date.start,
            end: date.end,
            project_id: rules::number_of(filters.get("project_id")),
            user_id: if all { user_id } else { Some(owner.id) },
        },
    )?;
    let data = report
        .projects_data
        .iter()
        .map(|p| {
            row(vec![
                ("id", json!(p.id)),
                ("name", json!(p.name)),
                ("client", json!(p.client.clone().unwrap_or_default())),
                ("total_hours", json!(p.total_hours)),
                ("billable_hours", json!(p.billable_hours)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("total_projects", json!(report.summary.projects_count)),
        ("total_hours", json!(report.summary.total_hours)),
        ("billable_hours", json!(report.summary.billable_hours)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_user(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    let all = twb_reports::store::can_view_all(owner);
    let user_id = rules::number_of(filters.get("user_id"));
    let report = twb_reports::pages::user_report(
        r,
        owner,
        &twb_reports::pages::UserFilters {
            start: date.start,
            end: date.end,
            user_id: if all { user_id } else { Some(owner.id) },
            project_id: rules::number_of(filters.get("project_id")),
        },
    )?;
    let data = report
        .rows
        .iter()
        .map(|u| {
            row(vec![
                ("username", json!(u.username)),
                ("hours", json!(u.hours)),
                ("billable_hours", json!(u.billable_hours)),
                ("entries_count", json!(u.entries_count)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("total_users", json!(report.summary.users_count)),
        ("total_hours", json!(report.summary.total_hours)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_task(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    let all = twb_reports::store::can_view_all(owner);
    let user_id = rules::number_of(filters.get("user_id"));
    let report = twb_reports::pages::task_report(
        r,
        owner,
        &twb_reports::pages::TaskFilters {
            start: date.start,
            end: date.end,
            project_id: rules::number_of(filters.get("project_id")),
            user_id: if all { user_id } else { Some(owner.id) },
        },
    )?;
    let data = report
        .rows
        .iter()
        .map(|t| {
            row(vec![
                ("task_id", json!(t.task_id)),
                ("task_name", json!(t.task_name)),
                ("project_name", json!(t.project_name)),
                ("status", json!(t.status)),
                ("hours", json!(t.hours)),
                ("entries_count", json!(t.entries_count)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("total_tasks", json!(report.summary.tasks_count)),
        ("total_hours", json!(report.summary.total_hours)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn unpaid_rows(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    let fields = client_custom_fields(r)?;
    let custom_filter = filters
        .get("custom_field_filter")
        .and_then(Value::as_object)
        .cloned()
        .filter(|m| !m.is_empty());
    let report = twb_reports::pages::unpaid_hours_report(
        r,
        owner,
        &twb_reports::pages::UnpaidFilters {
            start: date.start,
            end: date.end,
            client_id: rules::number_of(filters.get("client_id")),
        },
    )?;
    let can_view_all = twb_reports::store::can_view_all(owner);
    let effective_user = if can_view_all {
        rules::number_of(filters.get("user_id"))
    } else {
        None
    };
    let project_id = rules::number_of(filters.get("project_id"));
    let entry_ids: Vec<i64> = report
        .client_data
        .iter()
        .flat_map(|client| client.entries.iter().map(|entry| entry.id))
        .collect();
    let owners = entry_owner_project(r, &entry_ids)?;
    let mut data = Vec::new();
    let mut total_hours = Dec4::ZERO;
    for client in &report.client_data {
        if let Some(filter) = &custom_filter
            && !matches_custom_filter(&fields, Some(client.client_id), filter)
        {
            continue;
        }
        let salesman = client_field(&fields, Some(client.client_id), "salesman");
        for entry in &client.entries {
            if let Some(uid) = effective_user
                && owners.get(&entry.id).is_none_or(|(owner, _)| *owner != uid)
            {
                continue;
            }
            if let Some(pid) = project_id
                && owners
                    .get(&entry.id)
                    .is_none_or(|(_, project)| *project != Some(pid))
            {
                continue;
            }
            total_hours = total_hours.add(entry.hours)?;
            data.push(row(vec![
                ("id", json!(entry.id)),
                ("date", json!(entry.work_date.to_string())),
                ("project", json!(entry.project_name)),
                ("client", json!(client.client_name)),
                ("salesman", json!(salesman)),
                ("user", json!(entry.user_name)),
                ("duration", json!(entry.hours)),
                ("notes", json!(entry.notes.clone().unwrap_or_default())),
                ("billable", json!(true)),
                ("paid", json!(false)),
            ]));
        }
    }
    let summary = row(vec![
        ("total_entries", json!(data.len())),
        ("total_hours", json!(total_hours.round_to(2)?)),
        ("unpaid_only", json!(true)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_summary(r: &Reader, owner: &User) -> Result<ReportData> {
    let page = twb_reports::pages::summary_page(r, owner)?;
    let entries: i64 = page.top_projects.iter().map(|p| p.entries).sum();
    let data = page
        .top_projects
        .iter()
        .map(|p| {
            row(vec![
                ("project", json!(p.project_name)),
                ("hours", json!(p.hours)),
                ("entries", json!(p.entries)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("today_hours", json!(page.today_hours)),
        ("week_hours", json!(page.week_hours)),
        ("month_hours", json!(page.month_hours)),
        ("total_hours", json!(page.month_hours)),
        ("total_entries", json!(entries)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_profit(r: &Reader, owner: &User, date: &Dates, see_costs: bool) -> Result<ReportData> {
    require_all_reports(owner)?;
    let report = twb_reports::store::profitability(
        r,
        &twb_reports::store::ProfitFilters {
            start: date.start,
            end: date.end,
        },
    )?;
    let data = report
        .rows
        .iter()
        .map(|p| {
            let mut fields: Vec<(&str, Value)> = vec![("project", json!(p.project_name))];
            if see_costs {
                fields.push(("unknown_cost_hours", json!(p.unknown_cost_hours)));
            }
            row(fields)
        })
        .collect();
    let count = report.rows.len();
    let summary = row(vec![("total_projects", json!(count))]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_receivables(
    r: &Reader,
    owner: &User,
    filters: &Map<String, Value>,
    today: Date,
) -> Result<ReportData> {
    require_all_reports(owner)?;
    let as_of = filters
        .get("as_of")
        .and_then(Value::as_str)
        .and_then(rules::parse_date_loose)
        .unwrap_or(today);
    let report = twb_reports::store::receivables(
        r,
        &twb_reports::store::ReceivablesFilters {
            as_of,
            client_id: rules::number_of(filters.get("client_id")),
            currency: text_value(filters.get("currency")).filter(|s| !s.is_empty()),
        },
    )?;
    let data = report
        .invoices
        .iter()
        .map(|inv| {
            row(vec![
                ("id", json!(inv.id)),
                ("invoice_number", json!(inv.invoice_number)),
                ("client_name", json!(inv.client_name)),
                ("issue_date", json!(inv.issue_date.to_string())),
                ("due_date", json!(inv.due_date.to_string())),
                ("currency", json!(inv.currency)),
                ("age_days", json!(inv.age_days)),
                ("bucket", json!(inv.bucket)),
            ])
        })
        .collect();
    let count = report.invoices.len();
    let summary = row(vec![
        ("total_invoices", json!(count)),
        ("clients_count", json!(report.rows.len())),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_uninvoiced(
    r: &Reader,
    owner: &User,
    date: &Dates,
    filters: &Map<String, Value>,
) -> Result<ReportData> {
    require_all_reports(owner)?;
    let report = twb_reports::store::uninvoiced(
        r,
        &twb_reports::store::UninvoicedFilters {
            start: Some(date.start),
            end: Some(date.end),
            client_id: rules::number_of(filters.get("client_id")),
            project_id: rules::number_of(filters.get("project_id")),
        },
    )?;
    let count = report.projects.len();
    let data = report
        .projects
        .iter()
        .map(|p| {
            row(vec![
                ("project", json!(p.project_name)),
                ("client", json!(p.client_name.clone().unwrap_or_default())),
                ("hours", json!(p.hours)),
                ("entries", json!(p.entry_count)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("total_projects", json!(count)),
        ("total_hours", json!(report.total_hours)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn report_estimates(r: &Reader, owner: &User, filters: &Map<String, Value>) -> Result<ReportData> {
    let report = twb_reports::pages::estimates_vs_actuals(
        r,
        owner,
        rules::number_of(filters.get("project_id")),
    )?;
    let projects = report.projects.len();
    let tasks = report.tasks.len();
    let data = report
        .projects
        .iter()
        .map(|p| {
            row(vec![
                ("project", json!(p.project_name)),
                ("estimated_hours", json!(p.estimated_hours)),
                ("actual_hours", json!(p.actual_hours)),
                ("variance_hours", json!(p.variance_hours)),
                ("task_count", json!(p.task_count)),
            ])
        })
        .collect();
    let summary = row(vec![
        ("total_projects", json!(projects)),
        ("total_tasks", json!(tasks)),
    ]);
    Ok(ReportData {
        summary,
        data,
        truncated: false,
        limit: LIMIT,
    })
}

fn split_values(r: &Reader, owner: &User, date: &Dates, field: &str) -> Result<BTreeSet<String>> {
    let mut values = BTreeSet::new();
    let scope = owner.scope(r)?;
    let client_sql = format!(
        "SELECT custom_fields FROM clients WHERE status = 'active' AND custom_fields IS NOT NULL AND {}",
        scope.clients("id")
    );
    let mut q = r.prepare(&client_sql)?;
    let rows = q.query_map([], |x| x.get::<_, String>(0))?;
    for item in rows {
        let text = item?;
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text)
            && let Some(value) = map.get(field).and_then(rules::field_value_text)
        {
            values.insert(value);
        }
    }
    let all = twb_reports::store::can_view_all(owner);
    let entry_scope = twb_reports::store::entry_scope(r, owner, all)?;
    let entry_sql = format!(
        "SELECT c.custom_fields FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(p.client_id, t.client_id)
         WHERE {entry_scope} AND t.work_date BETWEEN ?1 AND ?2 AND c.custom_fields IS NOT NULL"
    );
    let mut q = r.prepare(&entry_sql)?;
    let rows = q.query_map(params![date.start, date.end], |x| x.get::<_, String>(0))?;
    for item in rows {
        let text = item?;
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text)
            && let Some(value) = map.get(field).and_then(rules::field_value_text)
        {
            values.insert(value);
        }
    }
    Ok(values)
}

/// The unique values of a custom field for the split scheduled report, in the scope of the owner.
pub fn custom_field_values_for(
    r: &Reader,
    owner_id: i64,
    start: Date,
    end: Date,
    field: &str,
) -> Result<Vec<String>> {
    let owner = User::load(r, owner_id)?
        .ok_or_else(|| Error::not_found(format!("User {owner_id} not found")))?;
    Ok(split_values(r, &owner, &Dates { start, end }, field)?
        .into_iter()
        .collect())
}

/// The unique values of a custom field for the split scheduled report.
pub fn custom_field_values(
    r: &Reader,
    owner_id: i64,
    start: Date,
    end: Date,
    field: &str,
) -> Result<Vec<String>> {
    custom_field_values_for(r, owner_id, start, end, field)
}

/// The old `generate_report_data(config, user_id)`. `config` is the saved view's JSON.
pub fn generate(r: &Reader, config: &Value, owner_id: i64) -> Result<ReportData> {
    generate_for(r, config, owner_id, None)
}

/// The same, with the amounts shown by the rights of `viewer_id` (the person who gets the mail);
/// `None`: the owner of the schedule. The rows stay those the owner may see.
pub fn generate_for(
    r: &Reader,
    config: &Value,
    owner_id: i64,
    viewer_id: Option<i64>,
) -> Result<ReportData> {
    let owner = User::load(r, owner_id)?
        .ok_or_else(|| Error::not_found(format!("User {owner_id} not found")))?;
    let viewer = match viewer_id.filter(|id| *id != owner_id) {
        Some(id) => User::load(r, id)?.unwrap_or_else(|| owner.clone()),
        None => owner.clone(),
    };
    let sees_prices = viewer.see_prices();
    let sees_costs = viewer.see_costs();
    let object = config.as_object().cloned().unwrap_or_default();
    let report = text_value(object.get("report"));
    let mut filters = object
        .get("filters")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if filters.is_empty() && object.contains_key("start_date") {
        filters = object.clone();
    }
    let kind = match text_value(object.get("data_source")) {
        Some(source) if !source.is_empty() => source,
        _ => match report.filter(|name| !name.is_empty()) {
            Some(name) => name,
            None => match text_value(object.get("report_type")).as_deref() {
                Some("invoice") => "invoices".to_owned(),
                _ => "time_entries".to_owned(),
            },
        },
    };
    let today = r.today_for(&owner)?;
    let date = dates_of(&filters, today);
    match kind.as_str() {
        "time_entries" | "time-entries" | "time" => {
            if kind == "time" && object.get("report").is_some() {
                report_time(r, &owner, &date, &filters)
            } else {
                time_entry_rows(r, &owner, &date, &filters)
            }
        }
        "unpaid-hours" | "unpaid" => unpaid_rows(r, &owner, &date, &filters),
        "projects" => {
            if object.contains_key("report") {
                report_project(r, &owner, &date, &filters)
            } else {
                old_projects(r, &filters)
            }
        }
        "project" => report_project(r, &owner, &date, &filters),
        "user" => report_user(r, &owner, &date, &filters),
        "task" | "tasks" => report_task(r, &owner, &date, &filters),
        "expenses" => old_expenses(r, &owner, &date, &filters, sees_prices),
        "invoices" | "invoice" => old_invoices(r, &owner, &date, &filters, sees_prices),
        "summary" => report_summary(r, &owner),
        "profit" => report_profit(r, &owner, &date, sees_costs),
        "receivables" => report_receivables(r, &owner, &filters, today),
        "uninvoiced" => report_uninvoiced(r, &owner, &date, &filters),
        "estimates-vs-actuals" => report_estimates(r, &owner, &filters),
        _ => Ok(ReportData {
            summary: Map::new(),
            data: Vec::new(),
            truncated: false,
            limit: LIMIT,
        }),
    }
}
