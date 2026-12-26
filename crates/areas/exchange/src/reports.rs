//! Report exports: project, user, task, unpaid hours, profit, payroll, labor-compliance and the
//! audit events CSV. Each one reads the tables of the areas that own the rows.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::params;
use rust_xlsxwriter::{Format, Workbook};
use serde_json::{Value, json};
use twb_core::axum::http::StatusCode;
use twb_core::table::{Cell, Column, Table};
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tz, User};
use twb_prices::money;

use crate::rules;

/// Rows with named columns, used by payroll and labor-compliance (dynamic headers).
#[derive(Debug, Clone)]
pub struct Tabular {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Tabular {
    pub fn to_json_rows(&self) -> Vec<Value> {
        self.rows
            .iter()
            .map(|row| {
                let mut map = serde_json::Map::new();
                for (i, header) in self.headers.iter().enumerate() {
                    map.insert(header.clone(), row.get(i).cloned().unwrap_or(Value::Null));
                }
                Value::Object(map)
            })
            .collect()
    }

    pub fn to_csv(&self, delimiter: char) -> String {
        let sep = delimiter.to_string();
        let mut out = self
            .headers
            .iter()
            .map(|h| csv_cell(h, delimiter))
            .collect::<Vec<_>>()
            .join(&sep);
        out.push_str("\r\n");
        for row in &self.rows {
            let line = row
                .iter()
                .map(|v| csv_cell(&value_text(v), delimiter))
                .collect::<Vec<_>>()
                .join(&sep);
            out.push_str(&line);
            out.push_str("\r\n");
        }
        out
    }

    pub fn to_xlsx(&self, sheet_name: &str) -> Result<Vec<u8>> {
        let mut book = Workbook::new();
        let sheet = book.add_worksheet();
        let name: String = sheet_name
            .chars()
            .filter(|c| !"[]:*?/\\'".contains(*c))
            .take(31)
            .collect();
        sheet.set_name(name).map_err(Error::internal)?;
        let bold = Format::new().set_bold();
        for (col, header) in self.headers.iter().enumerate() {
            sheet
                .write_string_with_format(0, col as u16, header, &bold)
                .map_err(Error::internal)?;
        }
        for (r, row) in self.rows.iter().enumerate() {
            for (col, value) in row.iter().enumerate() {
                let line = (r + 1) as u32;
                let column = col as u16;
                match value {
                    Value::Null => {}
                    Value::Bool(b) => {
                        sheet
                            .write_boolean(line, column, *b)
                            .map_err(Error::internal)?;
                    }
                    Value::Number(n) => {
                        let raw = n.as_f64().unwrap_or(0.0);
                        sheet
                            .write_number(line, column, raw)
                            .map_err(Error::internal)?;
                    }
                    Value::String(s) => {
                        sheet
                            .write_string(line, column, s)
                            .map_err(Error::internal)?;
                    }
                    other => {
                        sheet
                            .write_string(line, column, other.to_string())
                            .map_err(Error::internal)?;
                    }
                }
            }
        }
        book.save_to_buffer().map_err(Error::internal)
    }
}

fn csv_cell(text: &str, delimiter: char) -> String {
    if text.contains([delimiter, '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn dec_num(value: Dec4) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn dec_opt(value: Option<Dec4>) -> Value {
    value.map(dec_num).unwrap_or(Value::Null)
}

fn signed_hours(seconds: i64) -> Result<Dec4> {
    let raw = Dec4::hours_from_seconds(seconds)?.round_to(2)?;
    Ok(raw)
}

fn text(row: &rusqlite::Row, i: usize) -> rusqlite::Result<String> {
    Ok(row.get::<_, Option<String>>(i)?.unwrap_or_default())
}

fn opt_text(row: &rusqlite::Row, i: usize) -> rusqlite::Result<Option<String>> {
    row.get(i)
}

fn write_dec(
    sheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    col: u16,
    value: Dec4,
    format: &Format,
) -> Result<()> {
    sheet
        .write_number_with_format(row, col, value.raw() as f64 / Dec4::SCALE as f64, format)
        .map_err(Error::internal)?;
    Ok(())
}

fn write_money_number(
    sheet: &mut rust_xlsxwriter::Worksheet,
    row: u32,
    col: u16,
    value: Dec4,
    format: &Format,
) -> Result<()> {
    write_dec(sheet, row, col, value, format)
}

// ---------------------------------------------------------------------------
// Project report
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Target {
    Project(i64),
    Client(i64),
}

struct ProjectAgg {
    name: String,
    client: String,
    billable: bool,
    hourly_rate: Option<Dec4>,
    total_hours: Dec4,
    billable_hours: Dec4,
    billable_amount: Dec4,
    total_costs: Dec4,
    billable_costs: Dec4,
    fees: Dec4,
}

pub struct ReportExport {
    pub bytes: Vec<u8>,
    pub filename: String,
    pub delimiter: char,
}

pub fn project_report(
    r: &Reader,
    user: &User,
    query: &HashMap<String, String>,
) -> Result<ReportExport> {
    let today = r.today_for(user)?;
    let (start, end) = match rules::range_or_last_30(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
        today,
    ) {
        Ok(v) => v,
        Err(e) if query.get("start_date").is_some() || query.get("end_date").is_some() => {
            return Err(e);
        }
        Err(_) => (today.add_days(-30), today),
    };
    let project_id = query.get("project_id").and_then(|s| rules::parse_int(s));
    let user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    let can_view_all = user.is_admin || user.can("view_all_time_entries");
    if let Some(uid) = user_id
        && uid != user.id
        && !can_view_all
    {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to export other users' time entries",
        ));
    }
    let owner_filter = if !can_view_all {
        Some(user.id)
    } else {
        user_id
    };

    // One entry per finished hour: hours, billable hours and where it belongs.
    let mut clauses = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.work_date BETWEEN ?1 AND ?2".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(pid) = project_id {
        clauses.push("t.project_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(pid));
    }
    if let Some(uid) = owner_filter {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT t.project_id, t.client_id, t.duration_seconds, t.billable, p.billable, p.name, p.hourly_rate,
                coalesce(c.name, pc.name, '')
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = t.client_id
         LEFT JOIN clients pc ON pc.id = p.client_id
         WHERE {where_sql}"
    );
    let mut q = r.prepare(&sql)?;
    let mut aggs: BTreeMap<Target, ProjectAgg> = BTreeMap::new();
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values.clone()), |x| {
        let project_id: Option<i64> = x.get(0)?;
        let client_id: Option<i64> = x.get(1)?;
        let seconds: i64 = x.get::<_, Option<i64>>(2)?.unwrap_or(0);
        let billable: bool = x.get(3)?;
        let project_billable: Option<bool> = x.get(4)?;
        let name: Option<String> = x.get(5)?;
        let rate: Option<Dec4> = x.get(6)?;
        let client: String = text(x, 7)?;
        Ok((
            project_id,
            client_id,
            seconds,
            billable,
            project_billable,
            name,
            rate,
            client,
        ))
    })?;
    for row in rows {
        let (pid, cid, seconds, billable, project_billable, name, rate, client) = row?;
        let key = match pid {
            Some(id) => Target::Project(id),
            None => match cid {
                Some(id) => Target::Client(id),
                None => continue,
            },
        };
        let p_billable = project_billable.unwrap_or(true);
        let agg = aggs.entry(key).or_insert_with(|| ProjectAgg {
            name: name.clone().unwrap_or_else(|| "No project".to_owned()),
            client: client.clone(),
            billable: p_billable,
            hourly_rate: rate,
            total_hours: Dec4::ZERO,
            billable_hours: Dec4::ZERO,
            billable_amount: Dec4::ZERO,
            total_costs: Dec4::ZERO,
            billable_costs: Dec4::ZERO,
            fees: Dec4::ZERO,
        });
        let h = rules::hours(seconds);
        agg.total_hours = agg.total_hours.add(h)?;
        if billable && p_billable {
            agg.billable_hours = agg.billable_hours.add(h)?;
        }
    }

    // Billable money of the same hours.
    let money = money::billable_money(r, &where_sql, &values, false)?;
    let mut by_target: BTreeMap<Target, Dec4> = BTreeMap::new();
    for e in &money {
        let key = match e.project_id {
            Some(id) => Target::Project(id),
            None => match e.client_id {
                Some(id) => Target::Client(id),
                None => continue,
            },
        };
        let entry = by_target.entry(key).or_insert(Dec4::ZERO);
        *entry = entry.add(e.amount)?;
    }
    for (key, amount) in by_target {
        if let Some(agg) = aggs.get_mut(&key)
            && agg.billable
        {
            agg.billable_amount = amount;
        }
    }

    // Fees of fixed fee projects, for people who may see all and did not filter a user.
    if can_view_all && user_id.is_none() {
        let fees = twb_prices::fees::totals_by_project(r, start, end)?;
        for (pid, amount) in fees {
            if let Some(filter) = project_id
                && filter != pid
            {
                continue;
            }
            let key = Target::Project(pid);
            if let std::collections::btree_map::Entry::Vacant(e) = aggs.entry(key) {
                let found: Option<(String, String, Option<bool>, Option<Dec4>)> = r
                    .query_row(
                        "SELECT p.name, coalesce(c.name, ''), p.billable, p.hourly_rate
                         FROM projects p LEFT JOIN clients c ON c.id = p.client_id WHERE p.id = ?1",
                        [pid],
                        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
                    )
                    .ok();
                let Some((name, client, billable, rate)) = found else {
                    continue;
                };
                e.insert(ProjectAgg {
                    name,
                    client,
                    billable: billable.unwrap_or(true),
                    hourly_rate: rate,
                    total_hours: Dec4::ZERO,
                    billable_hours: Dec4::ZERO,
                    billable_amount: Dec4::ZERO,
                    total_costs: Dec4::ZERO,
                    billable_costs: Dec4::ZERO,
                    fees: Dec4::ZERO,
                });
            }
            aggs.entry(key).and_modify(|a| a.fees = amount);
        }
    }

    // Project costs in the period.
    let mut cost_clauses = vec!["cost_date BETWEEN ?1 AND ?2".to_owned()];
    let mut cost_values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if !can_view_all {
        cost_clauses.push("user_id = ?".to_owned());
        cost_values.push(twb_core::rusqlite::types::Value::Integer(user.id));
    } else if let Some(uid) = user_id {
        cost_clauses.push("user_id = ?".to_owned());
        cost_values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    let mut cq = r.prepare(&format!(
        "SELECT project_id, amount, billable FROM project_costs WHERE {}",
        cost_clauses.join(" AND ")
    ))?;
    let cost_rows = cq.query_map(twb_core::rusqlite::params_from_iter(cost_values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, Dec4>(1)?,
            x.get::<_, bool>(2)?,
        ))
    })?;
    for row in cost_rows {
        let (pid, amount, billable) = row?;
        if let Some(agg) = aggs.get_mut(&Target::Project(pid)) {
            agg.total_costs = agg.total_costs.add(amount)?;
            if billable {
                agg.billable_costs = agg.billable_costs.add(amount)?;
            }
        }
    }

    let cols = vec![
        Column::new("project", "Project"),
        Column::new("client", "Client"),
        Column::new("total_hours", "Total Hours").decimals(2),
        Column::new("billable_hours", "Billable Hours").decimals(2),
        Column::new("hourly_rate", "Hourly Rate")
            .price()
            .decimals(2),
        Column::new("billable_amount", "Billable Amount")
            .price()
            .decimals(2),
        Column::new("total_costs", "Total Costs").cost().decimals(2),
        Column::new("total_value", "Total Value").cost().decimals(2),
    ];
    let mut table = Table::new(format!("Project Report: {start} to {end}"), cols);
    let mut totals = [Dec4::ZERO, Dec4::ZERO, Dec4::ZERO, Dec4::ZERO, Dec4::ZERO];
    for agg in aggs.values() {
        let total_value = agg.billable_amount.add(agg.billable_costs)?.add(agg.fees)?;
        totals[0] = totals[0].add(agg.total_hours)?;
        totals[1] = totals[1].add(agg.billable_hours)?;
        totals[2] = totals[2].add(agg.billable_amount)?;
        totals[3] = totals[3].add(agg.total_costs)?;
        totals[4] = totals[4].add(total_value)?;
        table.row(vec![
            Cell::Text(agg.name.clone()),
            Cell::Text(agg.client.clone()),
            Cell::from(agg.total_hours),
            Cell::from(agg.billable_hours),
            agg.hourly_rate.into(),
            Cell::from(agg.billable_amount),
            Cell::from(agg.total_costs),
            Cell::from(total_value),
        ]);
    }
    table.row(vec![
        Cell::Text("TOTALS".to_owned()),
        Cell::Empty,
        Cell::from(totals[0]),
        Cell::from(totals[1]),
        Cell::Empty,
        Cell::from(totals[2]),
        Cell::from(totals[3]),
        Cell::from(totals[4]),
    ]);
    let bytes = table.xlsx(user)?;
    Ok(ReportExport {
        bytes,
        filename: format!("project_report_{start}_to_{end}.xlsx"),
        delimiter: ',',
    })
}

// ---------------------------------------------------------------------------
// User report (with overtime as the old util calculated it)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct Overtime {
    regular: Dec4,
    overtime: Dec4,
    undertime: Dec4,
    days_under: i64,
    days_with_overtime: i64,
}

struct UserSettings {
    standard_day: Dec4,
    standard_week: Option<Dec4>,
    mode: String,
    include_weekends: bool,
    week_start_day: i64,
}

fn user_settings(r: &Reader, user_id: i64) -> Result<UserSettings> {
    let row = r.query_row(
        "SELECT standard_hours_per_day, standard_hours_per_week, overtime_calculation_mode,
                overtime_include_weekends, week_start_day
         FROM users WHERE id = ?1",
        [user_id],
        |x| {
            Ok((
                x.get::<_, Dec4>(0)?,
                x.get::<_, Option<Dec4>>(1)?,
                text(x, 2)?,
                x.get::<_, bool>(3)?,
                x.get::<_, i64>(4)?,
            ))
        },
    )?;
    Ok(UserSettings {
        standard_day: row.0,
        standard_week: row.1,
        mode: row.2,
        include_weekends: row.3,
        week_start_day: row.4,
    })
}

fn overtime_for(r: &Reader, user_id: i64, start: Date, end: Date) -> Result<Overtime> {
    let settings = user_settings(r, user_id)?;
    let mut q = r.prepare(
        "SELECT work_date, coalesce(duration_seconds, 0) FROM time_entries
         WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3 ORDER BY start_time",
    )?;
    let rows = q.query_map(params![user_id, start, end], |x| {
        Ok((x.get::<_, Date>(0)?, x.get::<_, i64>(1)?))
    })?;
    let mut daily: BTreeMap<Date, Dec4> = BTreeMap::new();
    for row in rows {
        let (day, seconds) = row?;
        let h = rules::hours(seconds);
        let entry = daily.entry(day).or_insert(Dec4::ZERO);
        *entry = entry.add(h)?;
    }
    if settings.mode.eq_ignore_ascii_case("weekly") {
        let standard = settings
            .standard_week
            .filter(|v| !v.is_negative() && !v.is_zero())
            .unwrap_or(settings.standard_day.mul_round(Dec4::from_int(5)?, 2)?);
        let mut weeks: BTreeMap<Date, Dec4> = BTreeMap::new();
        for (day, hours) in &daily {
            let ws = day.week_start(settings.week_start_day);
            let entry = weeks.entry(ws).or_insert(Dec4::ZERO);
            *entry = entry.add(*hours)?;
        }
        let mut out = Overtime::default();
        for (ws, hours) in weeks {
            let we = ws.add_days(6);
            if ws >= start && we <= end {
                let regular = hours.min(standard);
                let overtime = hours.sub(standard)?.max(Dec4::ZERO);
                let undertime = standard.sub(hours)?.max(Dec4::ZERO);
                out.regular = out.regular.add(regular)?;
                out.overtime = out.overtime.add(overtime)?;
                out.undertime = out.undertime.add(undertime)?;
                if undertime > Dec4::ZERO {
                    out.days_under += 1;
                }
                if overtime > Dec4::ZERO {
                    out.days_with_overtime += 1;
                }
            } else {
                out.regular = out.regular.add(hours)?;
            }
        }
        out.regular = out.regular.round_to(2)?;
        out.overtime = out.overtime.round_to(2)?;
        out.undertime = out.undertime.round_to(2)?;
        return Ok(out);
    }
    let mut out = Overtime::default();
    for (day, hours) in &daily {
        if !settings.include_weekends && rules::is_weekend(*day) {
            out.overtime = out.overtime.add(*hours)?;
            continue;
        }
        if *hours <= settings.standard_day {
            out.regular = out.regular.add(*hours)?;
            let under = settings.standard_day.sub(*hours)?;
            if under > Dec4::ZERO {
                out.undertime = out.undertime.add(under)?;
                out.days_under += 1;
            }
        } else {
            out.regular = out.regular.add(settings.standard_day)?;
            out.overtime = out.overtime.add(hours.sub(settings.standard_day)?)?;
        }
        if *hours > settings.standard_day {
            out.days_with_overtime += 1;
        }
    }
    out.regular = out.regular.round_to(2)?;
    out.overtime = out.overtime.round_to(2)?;
    out.undertime = out.undertime.round_to(2)?;
    Ok(out)
}

pub fn user_report(
    r: &Reader,
    user: &User,
    query: &HashMap<String, String>,
) -> Result<ReportExport> {
    let today = r.today_for(user)?;
    let (start, end) = rules::range_or_last_30(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
        today,
    )?;
    let project_id = query.get("project_id").and_then(|s| rules::parse_int(s));
    let user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    let can_view_all = user.is_admin || user.can("view_all_time_entries");
    if let Some(uid) = user_id
        && uid != user.id
        && !can_view_all
    {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to export other users' time entries",
        ));
    }
    let mut clauses = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.work_date BETWEEN ?1 AND ?2".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(uid) = user_id {
        if can_view_all {
            clauses.push("t.user_id = ?".to_owned());
            values.push(twb_core::rusqlite::types::Value::Integer(uid));
        }
    } else if !can_view_all {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(user.id));
    }
    if let Some(pid) = project_id {
        clauses.push("t.project_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(pid));
    }
    let sql = format!(
        "SELECT t.user_id, coalesce(nullif(trim(coalesce(u.full_name, '')), ''), u.username, 'Unknown'),
                coalesce(t.duration_seconds, 0), t.billable
         FROM time_entries t LEFT JOIN users u ON u.id = t.user_id
         WHERE {}
         ORDER BY t.start_time DESC",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        Ok((
            x.get::<_, Option<i64>>(0)?,
            text(x, 1)?,
            x.get::<_, i64>(2)?,
            x.get::<_, bool>(3)?,
        ))
    })?;
    struct Totals {
        user_id: Option<i64>,
        hours: Dec4,
        billable: Dec4,
    }
    let mut groups: BTreeMap<String, Totals> = BTreeMap::new();
    for row in rows {
        let (uid, name, seconds, billable) = row?;
        let entry = groups.entry(name).or_insert(Totals {
            user_id: uid,
            hours: Dec4::ZERO,
            billable: Dec4::ZERO,
        });
        let h = rules::hours(seconds);
        entry.hours = entry.hours.add(h)?;
        if billable {
            entry.billable = entry.billable.add(h)?;
        }
    }
    let cols = vec![
        Column::new("user", "User"),
        Column::new("total_hours", "Total Hours").decimals(2),
        Column::new("regular_hours", "Regular Hours").decimals(2),
        Column::new("overtime_hours", "Overtime Hours").decimals(2),
        Column::new("undertime_hours", "Undertime Hours").decimals(2),
        Column::new("billable_hours", "Billable Hours").decimals(2),
        Column::new("days_with_overtime", "Days with Overtime"),
        Column::new("days_under", "Days Under"),
    ];
    let mut table = Table::new("User Report", cols);
    for (name, totals) in &groups {
        let ot = match totals.user_id {
            Some(uid) => overtime_for(r, uid, start, end)?,
            None => Overtime {
                regular: totals.hours,
                ..Overtime::default()
            },
        };
        table.row(vec![
            Cell::Text(name.clone()),
            Cell::from(totals.hours),
            Cell::from(ot.regular),
            Cell::from(ot.overtime),
            Cell::from(ot.undertime),
            Cell::from(totals.billable),
            Cell::Int(ot.days_with_overtime),
            Cell::Int(ot.days_under),
        ]);
    }
    let bytes = table.xlsx(user)?;
    Ok(ReportExport {
        bytes,
        filename: format!("user_report_{start}_{end}.xlsx"),
        delimiter: ',',
    })
}

// ---------------------------------------------------------------------------
// Task report
// ---------------------------------------------------------------------------

pub fn task_report(
    r: &Reader,
    user: &User,
    query: &HashMap<String, String>,
) -> Result<ReportExport> {
    let today = r.today_for(user)?;
    let (start, end) = rules::range_or_last_30(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
        today,
    )?;
    let project_id = query.get("project_id").and_then(|s| rules::parse_int(s));
    let user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    let can_view_all = user.is_admin || user.can("view_all_time_entries");
    if let Some(uid) = user_id
        && uid != user.id
        && !can_view_all
    {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to view other users' time entries",
        ));
    }
    let scope = user.scope(r)?;
    if let Some(pid) = project_id
        && !scope.allows_project(pid)
    {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to view this project",
        ));
    }
    let owner = if can_view_all { user_id } else { Some(user.id) };
    let mut clauses = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.work_date BETWEEN ?1 AND ?2".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(pid) = project_id {
        clauses.push("t.project_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(pid));
    } else if !can_view_all {
        clauses.push(scope.projects("t.project_id"));
    }
    if let Some(uid) = owner {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    let sql = format!(
        "SELECT k.id, k.name, coalesce(p.name, 'N/A'), k.status, k.completed_at,
                coalesce(sum(t.duration_seconds), 0)
         FROM tasks k JOIN time_entries t ON t.task_id = k.id
         LEFT JOIN projects p ON p.id = k.project_id
         WHERE {}
         GROUP BY k.id
         ORDER BY CASE WHEN k.status = 'done' THEN 0 ELSE 1 END, k.name",
        clauses.join(" AND ")
    );
    let tz = r.office_zone()?;
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            text(x, 1)?,
            text(x, 2)?,
            text(x, 3)?,
            opt_text(x, 4)?,
            x.get::<_, i64>(5)?,
        ))
    })?;
    let cols = vec![
        Column::new("task", "Task"),
        Column::new("project", "Project"),
        Column::new("status", "Status"),
        Column::new("completed_at", "Completed At"),
        Column::new("hours", "Hours").decimals(2),
    ];
    let mut table = Table::new("Task Report", cols);
    for row in rows {
        let (_id, name, project, status, completed_at, seconds) = row?;
        let completed = match completed_at.and_then(|s| Instant::parse(&s).ok()) {
            Some(instant) => rules::instant_date(instant, tz).to_string(),
            None => "N/A".to_owned(),
        };
        table.row(vec![
            Cell::Text(name),
            Cell::Text(project),
            Cell::Text(rules::title_words(&status)),
            Cell::Text(completed),
            Cell::from(rules::hours(seconds)),
        ]);
    }
    let bytes = table.xlsx(user)?;
    ext_placeholder();
    Ok(ReportExport {
        bytes,
        filename: format!("task_report_{start}_{end}.xlsx"),
        delimiter: ',',
    })
}

fn ext_placeholder() {}

// ---------------------------------------------------------------------------
// Unpaid hours (one summary sheet and one sheet per project)
// ---------------------------------------------------------------------------

struct UnpaidEntry {
    user: String,
    task: String,
    work_date: Date,
    start_time: Instant,
    end_time: Option<Instant>,
    seconds: i64,
    notes: String,
}

struct UnpaidProject {
    project: String,
    client: String,
    entries: Vec<UnpaidEntry>,
    hours: Dec4,
    amount: Dec4,
}

pub fn unpaid_hours(
    r: &Reader,
    user: &User,
    query: &HashMap<String, String>,
) -> Result<ReportExport> {
    let today = r.today_for(user)?;
    let (start, end) = rules::range_or_last_30(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
        today,
    )?;
    let client_id = query.get("client_id").and_then(|s| rules::parse_int(s));
    let can_view_all = user.is_admin || user.can("view_all_time_entries");
    let mut clauses = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.billable = 1".to_owned(),
        "t.work_date BETWEEN ?1 AND ?2".to_owned(),
        "NOT EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
                     WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.payment_status = 'fully_paid')".to_owned(),
        "(t.project_id IS NULL OR NOT EXISTS (SELECT 1 FROM projects fp WHERE fp.id = t.project_id AND fp.is_fixed_fee = 1)
          OR EXISTS (SELECT 1 FROM invoice_time_links l WHERE l.time_entry_id = t.id AND l.released_at IS NULL))".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if !can_view_all {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(user.id));
    }
    if let Some(cid) = client_id {
        clauses.push("(t.client_id = ? OR EXISTS (SELECT 1 FROM projects cp WHERE cp.id = t.project_id AND cp.client_id = ?))".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(cid));
        values.push(twb_core::rusqlite::types::Value::Integer(cid));
    }
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT t.project_id, t.client_id, coalesce(p.name, 'No project'),
                coalesce(c.name, pc.name, ''),
                coalesce(nullif(trim(coalesce(u.full_name, '')), ''), u.username, 'Unknown'),
                coalesce(k.name, '-'), t.work_date, t.start_time, t.end_time,
                coalesce(t.duration_seconds, 0), coalesce(t.notes, '')
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = t.client_id
         LEFT JOIN clients pc ON pc.id = p.client_id
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE {where_sql}"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values.clone()), |x| {
        Ok((
            x.get::<_, Option<i64>>(0)?,
            x.get::<_, Option<i64>>(1)?,
            text(x, 2)?,
            text(x, 3)?,
            text(x, 4)?,
            text(x, 5)?,
            x.get::<_, Date>(6)?,
            x.get::<_, Instant>(7)?,
            x.get::<_, Option<Instant>>(8)?,
            x.get::<_, i64>(9)?,
            text(x, 10)?,
        ))
    })?;
    let mut projects: BTreeMap<Target, UnpaidProject> = BTreeMap::new();
    for row in rows {
        let (
            pid,
            cid,
            project,
            client,
            user_name,
            task,
            work_date,
            start_time,
            end_time,
            seconds,
            notes,
        ) = row?;
        let key = match pid {
            Some(id) => Target::Project(id),
            None => match cid {
                Some(id) => Target::Client(id),
                None => continue,
            },
        };
        let entry = projects.entry(key).or_insert_with(|| UnpaidProject {
            project: project.clone(),
            client: client.clone(),
            entries: Vec::new(),
            hours: Dec4::ZERO,
            amount: Dec4::ZERO,
        });
        let h = rules::hours(seconds);
        entry.hours = entry.hours.add(h)?;
        entry.entries.push(UnpaidEntry {
            user: user_name,
            task,
            work_date,
            start_time,
            end_time,
            seconds,
            notes,
        });
    }
    let money_rows = money::billable_money(r, &where_sql, &values, false)?;
    let mut amounts: BTreeMap<Target, Dec4> = BTreeMap::new();
    for e in &money_rows {
        let key = match e.project_id {
            Some(id) => Target::Project(id),
            None => match e.client_id {
                Some(id) => Target::Client(id),
                None => continue,
            },
        };
        let entry = amounts.entry(key).or_insert(Dec4::ZERO);
        *entry = entry.add(e.amount)?;
    }
    for (key, amount) in amounts {
        if let Some(project) = projects.get_mut(&key) {
            project.amount = amount;
        }
    }
    let sees_prices = user.see_prices();
    let tz = r.office_zone()?;
    let mut book = Workbook::new();
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0.00");
    let hours_format = Format::new().set_num_format("0.00");
    {
        let summary = book.add_worksheet();
        summary.set_name("Summary").map_err(Error::internal)?;
        summary
            .write_string_with_format(
                0,
                0,
                format!("Unpaid Hours Report: {start} to {end}"),
                &Format::new().set_bold(),
            )
            .map_err(Error::internal)?;
        let headers: Vec<&str> = if sees_prices {
            vec!["Client", "Project", "Total Hours", "Estimated Amount"]
        } else {
            vec!["Client", "Project", "Total Hours"]
        };
        for (i, h) in headers.iter().enumerate() {
            summary
                .write_string_with_format(2, i as u16, *h, &bold)
                .map_err(Error::internal)?;
        }
        let mut row = 3u32;
        let mut total_hours = Dec4::ZERO;
        let mut total_amount = Dec4::ZERO;
        if projects.is_empty() {
            summary
                .write_string(3, 0, "No unpaid hours found for the selected period.")
                .map_err(Error::internal)?;
        } else {
            for project in projects.values() {
                summary
                    .write_string(row, 0, &project.client)
                    .map_err(Error::internal)?;
                summary
                    .write_string(row, 1, &project.project)
                    .map_err(Error::internal)?;
                write_dec(summary, row, 2, project.hours, &hours_format)?;
                total_hours = total_hours.add(project.hours)?;
                if sees_prices {
                    write_money_number(summary, row, 3, project.amount, &money)?;
                    total_amount = total_amount.add(project.amount)?;
                }
                row += 1;
            }
            row += 1;
            summary
                .write_string_with_format(row, 0, "TOTAL", &bold)
                .map_err(Error::internal)?;
            let hours_fmt = Format::new().set_bold().set_num_format("0.00");
            write_dec(summary, row, 2, total_hours, &hours_fmt)?;
            if sees_prices {
                let money_fmt = Format::new().set_bold().set_num_format("#,##0.00");
                write_money_number(summary, row, 3, total_amount, &money_fmt)?;
            }
        }
    }
    if !projects.is_empty() {
        let mut used_names: BTreeSet<String> = BTreeSet::new();
        used_names.insert("Summary".to_owned());
        for project in projects.values() {
            let mut base = if project.client.is_empty() {
                project.project.chars().take(31).collect::<String>()
            } else {
                let c: String = project.client.chars().take(15).collect();
                let p: String = project.project.chars().take(15).collect();
                format!("{c}-{p}")
            };
            base = base
                .chars()
                .map(|ch| if "\\/?*[]:".contains(ch) { '-' } else { ch })
                .collect();
            let mut name = base.clone();
            let mut n = 2;
            while used_names.contains(&name) || name.is_empty() {
                name = format!("{}-{n}", base.chars().take(28).collect::<String>());
                n += 1;
            }
            used_names.insert(name.clone());
            let sheet = book.add_worksheet();
            sheet.set_name(name).map_err(Error::internal)?;
            sheet
                .write_string_with_format(
                    0,
                    0,
                    format!(
                        "{} - {}",
                        if project.client.is_empty() {
                            "N/A"
                        } else {
                            &project.client
                        },
                        project.project
                    ),
                    &Format::new().set_bold(),
                )
                .map_err(Error::internal)?;
            sheet
                .write_string_with_format(1, 0, "Client:", &bold)
                .map_err(Error::internal)?;
            sheet
                .write_string(
                    1,
                    1,
                    if project.client.is_empty() {
                        "N/A"
                    } else {
                        &project.client
                    },
                )
                .map_err(Error::internal)?;
            sheet
                .write_string_with_format(2, 0, "Project:", &bold)
                .map_err(Error::internal)?;
            sheet
                .write_string(2, 1, &project.project)
                .map_err(Error::internal)?;
            sheet
                .write_string_with_format(3, 0, "Total Hours:", &bold)
                .map_err(Error::internal)?;
            write_dec(sheet, 3, 1, project.hours, &hours_format)?;
            if sees_prices {
                sheet
                    .write_string_with_format(4, 0, "Estimated Amount:", &bold)
                    .map_err(Error::internal)?;
                write_money_number(sheet, 4, 1, project.amount, &money)?;
            }
            let headers = [
                "User",
                "Task",
                "Date",
                "Start Time",
                "End Time",
                "Duration (hours)",
                "Notes",
            ];
            for (i, h) in headers.iter().enumerate() {
                sheet
                    .write_string_with_format(6, i as u16, *h, &bold)
                    .map_err(Error::internal)?;
            }
            let mut entries = project.entries.iter().collect::<Vec<_>>();
            entries.sort_by_key(|e| e.start_time);
            let mut row = 7u32;
            for entry in entries {
                sheet
                    .write_string(row, 0, &entry.user)
                    .map_err(Error::internal)?;
                sheet
                    .write_string(row, 1, &entry.task)
                    .map_err(Error::internal)?;
                sheet
                    .write_string(row, 2, entry.work_date.to_string())
                    .map_err(Error::internal)?;
                sheet
                    .write_string(
                        row,
                        3,
                        entry.start_time.local(tz).format("%H:%M:%S").to_string(),
                    )
                    .map_err(Error::internal)?;
                sheet
                    .write_string(
                        row,
                        4,
                        entry
                            .end_time
                            .map(|i| i.local(tz).format("%H:%M:%S").to_string())
                            .unwrap_or_else(|| "-".to_owned()),
                    )
                    .map_err(Error::internal)?;
                write_dec(sheet, row, 5, rules::hours(entry.seconds), &hours_format)?;
                sheet
                    .write_string(row, 6, &entry.notes)
                    .map_err(Error::internal)?;
                row += 1;
            }
            row += 1;
            sheet
                .write_string_with_format(row, 4, "TOTAL:", &bold)
                .map_err(Error::internal)?;
            let bold_hours = Format::new().set_bold().set_num_format("0.00");
            write_dec(sheet, row, 5, project.hours, &bold_hours)?;
        }
    }
    let bytes = book.save_to_buffer().map_err(Error::internal)?;
    Ok(ReportExport {
        bytes,
        filename: format!("unpaid_hours_report_{start}_{end}.xlsx"),
        delimiter: ',',
    })
}

// ---------------------------------------------------------------------------
// Profit report (admin only)
// ---------------------------------------------------------------------------

fn currency_code(code: Option<String>) -> String {
    let c = code.unwrap_or_default().trim().to_ascii_uppercase();
    if c.is_empty() { "EUR".to_owned() } else { c }
}

fn single_currency(amount: Dec4, codes: &BTreeSet<String>) -> Option<String> {
    if amount.is_zero() || codes.len() != 1 {
        None
    } else {
        codes.iter().next().cloned()
    }
}

#[derive(Debug, Clone)]
struct ProfitRow {
    project_name: String,
    revenue: Dec4,
    revenue_currency: Option<String>,
    revenue_mixed: bool,
    work_value: Dec4,
    labor_cost: Dec4,
    expenses: Dec4,
    expenses_currency: Option<String>,
    expenses_mixed: bool,
    project_costs: Dec4,
    project_costs_currency: Option<String>,
    project_costs_mixed: bool,
    margin: Option<Dec4>,
    margin_percent: Option<Dec4>,
    mixed: bool,
    unknown_cost_hours: Dec4,
}

pub fn profit_report(
    r: &Reader,
    user: &User,
    query: &HashMap<String, String>,
) -> Result<ReportExport> {
    if !user.is_admin {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Admin access required",
        ));
    }
    let today = r.today_for(user)?;
    let (start, end) = rules::range_or_last_30(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
        today,
    )?;
    let default_currency = currency_code(Some(r.setting::<String>("currency")?));
    let filter = "t.end_time IS NOT NULL AND t.work_date BETWEEN ?1 AND ?2";
    let values = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    let mut work_value: BTreeMap<Option<i64>, Dec4> = BTreeMap::new();
    for e in money::billable_money(r, filter, &values, false)? {
        let entry = work_value.entry(e.project_id).or_insert(Dec4::ZERO);
        *entry = entry.add(e.amount)?;
    }
    for (pid, amount) in twb_prices::fees::totals_by_project(r, start, end)? {
        let entry = work_value.entry(Some(pid)).or_insert(Dec4::ZERO);
        *entry = entry.add(amount)?;
    }
    let labor_rows = money::labor_cost(r, filter, &values)?;
    let mut labor: BTreeMap<Option<i64>, money::Total> = BTreeMap::new();
    for (pid, total) in money::totals(&labor_rows, |e| e.project_id)? {
        labor.insert(pid, total);
    }
    let mut expenses: BTreeMap<Option<i64>, Dec4> = BTreeMap::new();
    let mut expense_codes: BTreeMap<Option<i64>, BTreeSet<String>> = BTreeMap::new();
    {
        let mut q = r.prepare(
            "SELECT project_id, currency_code, sum(amount + coalesce(tax_amount, 0))
             FROM expenses WHERE expense_date BETWEEN ?1 AND ?2 AND status <> 'rejected'
             GROUP BY project_id, currency_code",
        )?;
        let rows = q.query_map(params![start, end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, Option<String>>(1)?,
                x.get::<_, Dec4>(2)?,
            ))
        })?;
        for row in rows {
            let (pid, code, amount) = row?;
            let entry = expenses.entry(pid).or_insert(Dec4::ZERO);
            *entry = entry.add(amount)?;
            if !amount.is_zero() {
                expense_codes
                    .entry(pid)
                    .or_default()
                    .insert(currency_code(code));
            }
        }
    }
    let mut costs: BTreeMap<Option<i64>, Dec4> = BTreeMap::new();
    let mut cost_codes: BTreeMap<Option<i64>, BTreeSet<String>> = BTreeMap::new();
    {
        let mut q = r.prepare(
            "SELECT project_id, currency_code, sum(amount) FROM project_costs
             WHERE cost_date BETWEEN ?1 AND ?2 GROUP BY project_id, currency_code",
        )?;
        let rows = q.query_map(params![start, end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, Option<String>>(1)?,
                x.get::<_, Dec4>(2)?,
            ))
        })?;
        for row in rows {
            let (pid, code, amount) = row?;
            let entry = costs.entry(pid).or_insert(Dec4::ZERO);
            *entry = entry.add(amount)?;
            if !amount.is_zero() {
                cost_codes
                    .entry(pid)
                    .or_default()
                    .insert(currency_code(code));
            }
        }
    }
    let mut revenue: BTreeMap<Option<i64>, Dec4> = BTreeMap::new();
    let mut revenue_codes: BTreeMap<Option<i64>, BTreeSet<String>> = BTreeMap::new();
    {
        let mut q = r.prepare(
            "SELECT i.project_id, coalesce(pay.currency, i.currency_code), sum(pay.amount)
             FROM payments pay JOIN invoices i ON i.id = pay.invoice_id
             WHERE pay.payment_date BETWEEN ?1 AND ?2 AND pay.status = 'completed'
             GROUP BY i.project_id, coalesce(pay.currency, i.currency_code)",
        )?;
        let rows = q.query_map(params![start, end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, Option<String>>(1)?,
                x.get::<_, Dec4>(2)?,
            ))
        })?;
        for row in rows {
            let (pid, code, amount) = row?;
            let entry = revenue.entry(pid).or_insert(Dec4::ZERO);
            *entry = entry.add(amount)?;
            if !amount.is_zero() {
                revenue_codes
                    .entry(pid)
                    .or_default()
                    .insert(currency_code(code));
            }
        }
    }
    let mut names: HashMap<i64, String> = HashMap::new();
    {
        let mut q = r.prepare("SELECT id, name FROM projects")?;
        let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            names.insert(id, name);
        }
    }
    let mut ids: BTreeSet<Option<i64>> = BTreeSet::new();
    ids.extend(work_value.keys());
    ids.extend(labor.keys());
    ids.extend(expenses.keys());
    ids.extend(costs.keys());
    ids.extend(revenue.keys());
    let mut rows_out: Vec<ProfitRow> = Vec::new();
    for pid in ids {
        let rev = revenue.get(&pid).copied().unwrap_or(Dec4::ZERO);
        let wv = work_value.get(&pid).copied().unwrap_or(Dec4::ZERO);
        let lc_total = labor.get(&pid).copied().unwrap_or_default();
        let lc = lc_total.amount;
        let unknown = lc_total.unknown_hours;
        let exp = expenses.get(&pid).copied().unwrap_or(Dec4::ZERO);
        let pc = costs.get(&pid).copied().unwrap_or(Dec4::ZERO);
        let total_cost = lc.add(exp)?.add(pc)?;
        let profit = wv.sub(total_cost)?;
        let exp_set = expense_codes.get(&pid).cloned().unwrap_or_default();
        let cost_set = cost_codes.get(&pid).cloned().unwrap_or_default();
        let rev_set = revenue_codes.get(&pid).cloned().unwrap_or_default();
        let mut profit_currencies: BTreeSet<String> = BTreeSet::new();
        if !wv.is_zero() || !lc.is_zero() {
            profit_currencies.insert(default_currency.clone());
        }
        profit_currencies.extend(exp_set.iter().cloned());
        profit_currencies.extend(cost_set.iter().cloned());
        let mixed = profit_currencies.len() > 1;
        let (margin, margin_percent) = if mixed {
            (None, None)
        } else {
            let pct = if wv.is_zero() {
                Some(Dec4::ZERO)
            } else {
                Some(
                    profit
                        .div_to(wv, 4)?
                        .mul(Dec4::from_int(100)?)?
                        .round_to(2)?,
                )
            };
            (Some(profit), pct)
        };
        let name = match pid {
            None => "No project".to_owned(),
            Some(id) => names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| format!("Project {id}")),
        };
        rows_out.push(ProfitRow {
            project_name: name,
            revenue: rev,
            revenue_currency: single_currency(rev, &rev_set),
            revenue_mixed: rev_set.len() > 1,
            work_value: wv,
            labor_cost: lc,
            expenses: exp,
            expenses_currency: single_currency(exp, &exp_set),
            expenses_mixed: exp_set.len() > 1,
            project_costs: pc,
            project_costs_currency: single_currency(pc, &cost_set),
            project_costs_mixed: cost_set.len() > 1,
            margin,
            margin_percent,
            mixed,
            unknown_cost_hours: unknown,
        });
    }
    rows_out.sort_by(|a, b| a.project_name.cmp(&b.project_name));

    // Column totals, with the old mixed-currency rules.
    let column_total = |key: fn(&ProfitRow) -> Dec4,
                        currency: Option<fn(&ProfitRow) -> Option<String>>,
                        mixed_flag: Option<fn(&ProfitRow) -> bool>|
     -> (Option<Dec4>, Option<String>, bool) {
        let mut total = Dec4::ZERO;
        let mut codes: BTreeSet<String> = BTreeSet::new();
        let mut mixed = false;
        for row in &rows_out {
            let amount = key(row);
            total = total.add(amount).unwrap_or(Dec4::MAX);
            if mixed_flag.is_some_and(|f| f(row)) {
                mixed = true;
                continue;
            }
            if amount.is_zero() {
                continue;
            }
            let code = match currency {
                Some(f) => f(row),
                None => Some(default_currency.clone()),
            };
            match code {
                Some(c) => {
                    codes.insert(c);
                }
                None => mixed = true,
            }
        }
        if mixed || codes.len() > 1 {
            return (None, None, true);
        }
        let currency = if codes.len() == 1 {
            codes.into_iter().next()
        } else {
            Some(default_currency.clone())
        };
        (Some(total), currency, false)
    };
    let (work_value_total, work_value_currency, work_value_mixed) =
        column_total(|r| r.work_value, None, None);
    let (revenue_total, revenue_currency, revenue_mixed) = column_total(
        |r| r.revenue,
        Some(|r| r.revenue_currency.clone()),
        Some(|r| r.revenue_mixed),
    );
    let (labor_total, labor_currency, labor_mixed) = column_total(|r| r.labor_cost, None, None);
    let (expenses_total, expenses_currency, expenses_mixed) = column_total(
        |r| r.expenses,
        Some(|r| r.expenses_currency.clone()),
        Some(|r| r.expenses_mixed),
    );
    let (costs_total, costs_currency, costs_mixed) = column_total(
        |r| r.project_costs,
        Some(|r| r.project_costs_currency.clone()),
        Some(|r| r.project_costs_mixed),
    );
    let mut profit_currencies: BTreeSet<String> = BTreeSet::new();
    let mut profit_mixed = rows_out.iter().any(|r| r.mixed);
    for row in &rows_out {
        if !row.work_value.is_zero() || !row.labor_cost.is_zero() {
            profit_currencies.insert(default_currency.clone());
        }
        if row.expenses_mixed || row.project_costs_mixed {
            profit_mixed = true;
            continue;
        }
        if !row.expenses.is_zero() {
            match &row.expenses_currency {
                Some(c) => {
                    profit_currencies.insert(c.clone());
                }
                None => profit_mixed = true,
            }
        }
        if !row.project_costs.is_zero() {
            match &row.project_costs_currency {
                Some(c) => {
                    profit_currencies.insert(c.clone());
                }
                None => profit_mixed = true,
            }
        }
    }
    if profit_currencies.len() > 1 {
        profit_mixed = true;
    }
    let (margin_total, margin_currency, margin_percent_total) = if profit_mixed {
        (None, None, None)
    } else {
        let mut margin = Dec4::ZERO;
        for row in &rows_out {
            margin = margin.add(row.margin.unwrap_or(Dec4::ZERO))?;
        }
        let currency = if profit_currencies.len() == 1 {
            profit_currencies.iter().next().cloned()
        } else {
            Some(default_currency.clone())
        };
        let pct = match work_value_total {
            Some(wv) if !wv.is_zero() => Some(
                margin
                    .div_to(wv, 4)?
                    .mul(Dec4::from_int(100)?)?
                    .round_to(2)?,
            ),
            _ => Some(Dec4::ZERO),
        };
        (Some(margin), currency, pct)
    };
    let unknown_total: Dec4 = rows_out.iter().fold(Dec4::ZERO, |acc, row| {
        acc.add(row.unknown_cost_hours).unwrap_or(acc)
    });
    let mixed_currency = work_value_mixed
        || revenue_mixed
        || labor_mixed
        || expenses_mixed
        || costs_mixed
        || profit_mixed;

    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet.set_name("Profit Report").map_err(Error::internal)?;
    let bold = Format::new().set_bold();
    let money_fmt = Format::new().set_num_format("#,##0.00");
    let hours_fmt = Format::new().set_num_format("0.00");
    let percent_fmt = Format::new().set_num_format("0.00\"%\"");
    sheet
        .write_string(0, 0, format!("Profit Report: {start} to {end}"))
        .map_err(Error::internal)?;
    let headers = [
        "Project",
        "Value of Work",
        "Payments Received",
        "Cost of People",
        "Expenses",
        "Other Costs",
        "Profit",
        "Profit %",
        "Hours Without Cost",
    ];
    for (i, h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(2, i as u16, *h, &bold)
            .map_err(Error::internal)?;
    }
    let mut row = 3u32;
    for r_row in &rows_out {
        sheet
            .write_string(row, 0, &r_row.project_name)
            .map_err(Error::internal)?;
        write_dec(sheet, row, 1, r_row.work_value, &money_fmt)?;
        if r_row.revenue_mixed {
            sheet
                .write_string(row, 2, "Mixed currencies")
                .map_err(Error::internal)?;
        } else {
            write_dec(sheet, row, 2, r_row.revenue, &money_fmt)?;
        }
        write_dec(sheet, row, 3, r_row.labor_cost, &money_fmt)?;
        if r_row.expenses_mixed {
            sheet
                .write_string(row, 4, "Mixed currencies")
                .map_err(Error::internal)?;
        } else {
            write_dec(sheet, row, 4, r_row.expenses, &money_fmt)?;
        }
        if r_row.project_costs_mixed {
            sheet
                .write_string(row, 5, "Mixed currencies")
                .map_err(Error::internal)?;
        } else {
            write_dec(sheet, row, 5, r_row.project_costs, &money_fmt)?;
        }
        if r_row.mixed {
            sheet
                .write_string(row, 6, "Mixed currencies")
                .map_err(Error::internal)?;
            sheet.write_string(row, 7, "—").map_err(Error::internal)?;
        } else {
            write_dec(
                sheet,
                row,
                6,
                r_row.margin.unwrap_or(Dec4::ZERO),
                &money_fmt,
            )?;
            write_dec(
                sheet,
                row,
                7,
                r_row.margin_percent.unwrap_or(Dec4::ZERO),
                &percent_fmt,
            )?;
        }
        write_dec(sheet, row, 8, r_row.unknown_cost_hours, &hours_fmt)?;
        row += 1;
    }
    sheet
        .write_string_with_format(row, 0, "TOTALS", &bold)
        .map_err(Error::internal)?;
    let money_columns = [
        (1, work_value_total),
        (2, revenue_total),
        (3, labor_total),
        (4, expenses_total),
        (5, costs_total),
        (6, margin_total),
    ];
    for (col, value) in money_columns {
        match value {
            Some(v) => write_dec(sheet, row, col, v, &money_fmt)?,
            None => {
                sheet
                    .write_string(row, col, "Mixed currencies")
                    .map_err(Error::internal)?;
            }
        }
    }
    match margin_percent_total {
        Some(v) => write_dec(sheet, row, 7, v, &percent_fmt)?,
        None => {
            sheet.write_string(row, 7, "—").map_err(Error::internal)?;
        }
    }
    write_dec(sheet, row, 8, unknown_total, &hours_fmt)?;
    let mut note_row = row + 2;
    if mixed_currency {
        let all_codes: BTreeSet<String> = expense_codes
            .values()
            .flatten()
            .chain(cost_codes.values().flatten())
            .chain(revenue_codes.values().flatten())
            .cloned()
            .chain([default_currency.clone()])
            .collect();
        let labels = all_codes.into_iter().collect::<Vec<_>>().join(", ");
        sheet
            .write_string(
                note_row,
                0,
                format!("Amounts use different currencies ({labels}); money totals are not added."),
            )
            .map_err(Error::internal)?;
        note_row += 1;
    }
    if !unknown_total.is_zero() {
        sheet
            .write_string(
                note_row,
                0,
                format!(
                    "{} hours have no known cost, so the real profit is lower",
                    unknown_total.format(2)?
                ),
            )
            .map_err(Error::internal)?;
    }
    let _ = (
        work_value_currency,
        revenue_currency,
        labor_currency,
        expenses_currency,
        costs_currency,
        margin_currency,
    );
    let bytes = book.save_to_buffer().map_err(Error::internal)?;
    Ok(ReportExport {
        bytes,
        filename: format!("profit_report_{start}_{end}.xlsx"),
        delimiter: ',',
    })
}

// ---------------------------------------------------------------------------
// Payroll export
// ---------------------------------------------------------------------------

const DEFAULT_PAYROLL_COLUMNS: &[&str] = &[
    "user_id",
    "username",
    "employee_id",
    "week_year",
    "week_number",
    "period_start",
    "period_end",
    "project_code",
    "hours",
    "billable_hours",
    "non_billable_hours",
    "rate",
    "amount",
    "earning_code",
    "cost_center",
];

struct PayrollTemplate {
    columns: Vec<String>,
    grouping: String,
    delimiter: char,
}

fn payroll_template(r: &Reader, template_id: Option<i64>) -> Result<PayrollTemplate> {
    let read = |id: Option<i64>, default_only: bool| -> Result<Option<PayrollTemplate>> {
        let row: Option<(String, String, String)> = if let Some(id) = id {
            r.query_row(
                "SELECT columns, grouping, delimiter FROM payroll_export_templates WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .ok()
        } else if default_only {
            r.query_row(
                "SELECT columns, grouping, delimiter FROM payroll_export_templates WHERE is_default = 1 ORDER BY id LIMIT 1",
                [],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .ok()
        } else {
            None
        };
        Ok(row.map(|(columns, grouping, delimiter)| {
            let parsed: Vec<String> = serde_json::from_str(&columns).unwrap_or_default();
            let columns = if parsed.is_empty() {
                DEFAULT_PAYROLL_COLUMNS
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect()
            } else {
                parsed
            };
            PayrollTemplate {
                columns,
                grouping: if grouping.trim().is_empty() {
                    "week".to_owned()
                } else {
                    grouping.trim().to_ascii_lowercase()
                },
                delimiter: delimiter.chars().next().unwrap_or(','),
            }
        }))
    };
    if let Some(found) = read(template_id, false)? {
        return Ok(found);
    }
    if let Some(found) = read(None, true)? {
        return Ok(found);
    }
    Ok(PayrollTemplate {
        columns: DEFAULT_PAYROLL_COLUMNS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        grouping: "week".to_owned(),
        delimiter: ',',
    })
}

struct PayrollBucket {
    user_id: i64,
    username: String,
    week_year: i32,
    week_number: u32,
    period_start: Date,
    period_end: Date,
    project: Option<(i64, String)>,
    seconds: i64,
    billable_seconds: i64,
    rate: Option<Dec4>,
}

pub fn payroll(r: &Reader, user: &User, query: &HashMap<String, String>) -> Result<ReportExport> {
    let (start, end) = rules::required_range(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
    )?;
    let mut user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    if !user.is_admin {
        user_id = Some(user.id);
    }
    let approved_only =
        rules::flag(query.get("approved_only").map(String::as_str), Some(false)).unwrap_or(false);
    let closed_only =
        rules::flag(query.get("closed_only").map(String::as_str), Some(false)).unwrap_or(false);
    let fmt = query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "csv".to_owned());
    if fmt != "csv" && fmt != "xlsx" {
        return Err(Error::field("format", "Choose csv or xlsx."));
    }
    let template_id = query.get("template_id").and_then(|s| rules::parse_int(s));
    let template = payroll_template(r, template_id)?;

    let mut clauses = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.work_date BETWEEN ?1 AND ?2".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(uid) = user_id {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    let sql = format!(
        "SELECT t.user_id, coalesce(u.username, ''), t.work_date, t.project_id,
                coalesce(p.code, p.name, ''), p.hourly_rate, coalesce(t.duration_seconds, 0), t.billable
         FROM time_entries t
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN projects p ON p.id = t.project_id
         WHERE {} ORDER BY t.start_time, t.id",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            text(x, 1)?,
            x.get::<_, Date>(2)?,
            x.get::<_, Option<i64>>(3)?,
            text(x, 4)?,
            x.get::<_, Option<Dec4>>(5)?,
            x.get::<_, i64>(6)?,
            x.get::<_, bool>(7)?,
        ))
    })?;
    let period_status = |uid: i64, day: Date| -> Result<String> {
        let status: Option<String> = r
            .query_row(
                "SELECT status FROM timesheet_periods WHERE user_id = ?1 AND period_type = 'weekly'
                 AND period_start <= ?2 AND period_end >= ?2 ORDER BY id LIMIT 1",
                params![uid, day],
                |x| x.get(0),
            )
            .ok();
        Ok(status.unwrap_or_else(|| "draft".to_owned()))
    };
    struct GroupKey {
        user_id: i64,
        year: i32,
        week: u32,
        day: Option<Date>,
        project: Option<i64>,
    }
    impl PartialEq for GroupKey {
        fn eq(&self, other: &Self) -> bool {
            self.user_id == other.user_id
                && self.year == other.year
                && self.week == other.week
                && self.day == other.day
                && self.project == other.project
        }
    }
    impl Eq for GroupKey {}
    impl std::hash::Hash for GroupKey {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            self.user_id.hash(state);
            self.year.hash(state);
            self.week.hash(state);
            self.day.map(|d| d.to_string()).hash(state);
            self.project.hash(state);
        }
    }
    let mut buckets: Vec<(GroupKey, PayrollBucket)> = Vec::new();
    let mut index: HashMap<GroupKey, usize> = HashMap::new();
    for row in rows {
        let (uid, username, day, project_id, project_code, rate, seconds, billable) = row?;
        if approved_only || closed_only {
            let status = period_status(uid, day)?;
            if approved_only && status != "approved" {
                continue;
            }
            if closed_only && status != "closed" {
                continue;
            }
        }
        let (year, week, monday, sunday) = rules::iso_week(day);
        let grouping = template.grouping.as_str();
        let key = match grouping {
            "day" => GroupKey {
                user_id: uid,
                year,
                week,
                day: Some(day),
                project: project_id,
            },
            "project" => GroupKey {
                user_id: uid,
                year,
                week,
                day: None,
                project: project_id,
            },
            _ => GroupKey {
                user_id: uid,
                year,
                week,
                day: None,
                project: None,
            },
        };
        let slot = if let Some(existing) = index.get(&key) {
            *existing
        } else {
            let pos = buckets.len();
            index.insert(
                GroupKey {
                    user_id: key.user_id,
                    year: key.year,
                    week: key.week,
                    day: key.day,
                    project: key.project,
                },
                pos,
            );
            buckets.push((
                GroupKey {
                    user_id: key.user_id,
                    year: key.year,
                    week: key.week,
                    day: key.day,
                    project: key.project,
                },
                PayrollBucket {
                    user_id: uid,
                    username: username.clone(),
                    week_year: year,
                    week_number: week,
                    period_start: if grouping == "day" { day } else { monday },
                    period_end: if grouping == "day" { day } else { sunday },
                    project: project_id.map(|id| {
                        let code = if project_code.is_empty() {
                            String::new()
                        } else {
                            project_code.clone()
                        };
                        (id, code)
                    }),
                    seconds: 0,
                    billable_seconds: 0,
                    rate: if grouping == "week" || grouping == "project" || grouping == "day" {
                        rate
                    } else {
                        None
                    },
                },
            ));
            pos
        };
        let bucket = &mut buckets[slot].1;
        bucket.seconds += seconds;
        if billable {
            bucket.billable_seconds += seconds;
        }
    }
    let mut rows_out: Vec<HashMap<String, Value>> = Vec::new();
    for (_, bucket) in &buckets {
        let hours = rules::hours(bucket.seconds);
        let billable_hours = rules::hours(bucket.billable_seconds);
        let non_billable = rules::hours(bucket.seconds - bucket.billable_seconds);
        let rate = bucket.rate.map(|r| r.round_to(2)).transpose()?;
        let amount = match rate {
            Some(rate) => Dec4::hours_from_seconds(bucket.seconds)?
                .mul(rate)?
                .round_to(2)?,
            None => Dec4::ZERO,
        };
        let mut map: HashMap<String, Value> = HashMap::new();
        map.insert("user_id".to_owned(), Value::from(bucket.user_id));
        map.insert(
            "username".to_owned(),
            Value::String(bucket.username.clone()),
        );
        map.insert("employee_id".to_owned(), Value::from(bucket.user_id));
        map.insert("week_year".to_owned(), Value::from(bucket.week_year));
        map.insert("week_number".to_owned(), Value::from(bucket.week_number));
        map.insert(
            "period_start".to_owned(),
            Value::String(bucket.period_start.to_string()),
        );
        map.insert(
            "period_end".to_owned(),
            Value::String(bucket.period_end.to_string()),
        );
        map.insert(
            "project_id".to_owned(),
            bucket
                .project
                .as_ref()
                .map(|(id, _)| Value::from(*id))
                .unwrap_or(Value::Null),
        );
        map.insert(
            "project_code".to_owned(),
            Value::String(
                bucket
                    .project
                    .as_ref()
                    .map(|(_, c)| c.clone())
                    .unwrap_or_default(),
            ),
        );
        map.insert("hours".to_owned(), dec_num(hours));
        map.insert("billable_hours".to_owned(), dec_num(billable_hours));
        map.insert("non_billable_hours".to_owned(), dec_num(non_billable));
        map.insert("rate".to_owned(), dec_opt(rate));
        map.insert("amount".to_owned(), dec_num(amount));
        map.insert("earning_code".to_owned(), Value::String("REG".to_owned()));
        map.insert("cost_center".to_owned(), Value::String(String::new()));
        rows_out.push(map);
    }
    rows_out.sort_by(|a, b| {
        let key = |m: &HashMap<String, Value>| -> (i64, i64, String, String) {
            (
                m.get("week_year").and_then(Value::as_i64).unwrap_or(0),
                m.get("week_number").and_then(Value::as_i64).unwrap_or(0),
                m.get("project_code")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                m.get("username")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            )
        };
        key(a).cmp(&key(b))
    });
    let mut tab = Tabular {
        headers: template.columns.clone(),
        rows: Vec::new(),
    };
    for map in &rows_out {
        let row = template
            .columns
            .iter()
            .map(|col| {
                map.get(col)
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new()))
            })
            .collect();
        tab.rows.push(row);
    }
    let (bytes, ext) = if fmt == "xlsx" {
        (tab.to_xlsx("Payroll")?, "xlsx")
    } else {
        (tab.to_csv(template.delimiter).into_bytes(), "csv")
    };
    Ok(ReportExport {
        bytes,
        filename: format!("payroll_export_{start}_{end}.{ext}"),
        delimiter: template.delimiter,
    })
}

// ---------------------------------------------------------------------------
// Labor-compliance presets
// ---------------------------------------------------------------------------

pub fn labor_presets() -> Value {
    json!({"presets": [
        {"id": "belgium-attendance", "name": "Belgium attendance (inspector)",
         "description": "Daily attendance periods, breaks, rest, and overtime for Belgian labor inspection.",
         "kind": "attendance", "default_weekly_threshold": null, "settings_key": null},
        {"id": "eu-wtd", "name": "EU Working Time Directive",
         "description": "Weekly hours vs EU WTD threshold (default 48h); flags weeks over the limit.",
         "kind": "weekly_hours", "default_weekly_threshold": 48.0, "settings_key": "weekly_hour_limit"},
        {"id": "us-flsa", "name": "US FLSA overtime",
         "description": "Weekly hours with FLSA overtime (>40h/week by default).",
         "kind": "weekly_hours", "default_weekly_threshold": 40.0, "settings_key": "compliance_standard_weekly_hours"},
    ]})
}

pub fn labor_compliance(
    r: &Reader,
    preset_id: &str,
    start: Date,
    end: Date,
    user_id: Option<i64>,
    weekly_threshold: Option<&str>,
    overages_only: bool,
) -> Result<(Tabular, Value)> {
    let preset = preset_id.trim().to_ascii_lowercase();
    let (name, kind) = match preset.as_str() {
        "belgium-attendance" => ("Belgium attendance (inspector)", "attendance"),
        "eu-wtd" => ("EU Working Time Directive", "weekly_hours"),
        "us-flsa" => ("US FLSA overtime", "weekly_hours"),
        _ => return Err(Error::not_found("Unknown labor-compliance preset")),
    };
    let mut meta = serde_json::Map::new();
    meta.insert("preset_id".to_owned(), Value::String(preset.clone()));
    meta.insert("preset_name".to_owned(), Value::String(name.to_owned()));
    meta.insert("start_date".to_owned(), Value::String(start.to_string()));
    meta.insert("end_date".to_owned(), Value::String(end.to_string()));
    if kind == "attendance" {
        let (tab, _) = attendance_rows(r, start, end, user_id)?;
        return Ok((tab, Value::Object(meta)));
    }
    let threshold = match weekly_threshold.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => rules::parse_dec(raw)?,
        None => {
            let key = if preset == "us-flsa" {
                "compliance_standard_weekly_hours"
            } else {
                "weekly_hour_limit"
            };
            let value: Dec4 = r.setting::<Dec4>(key)?;
            if value.is_zero() && preset == "us-flsa" {
                Dec4::from_int(40)?
            } else if value.is_zero() {
                Dec4::from_int(48)?
            } else {
                value
            }
        }
    };
    meta.insert("weekly_threshold".to_owned(), dec_num(threshold));
    let earning_label = if preset == "us-flsa" {
        "OT"
    } else {
        "OVER_LIMIT"
    };

    let mut clauses = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.work_date BETWEEN ?1 AND ?2".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(uid) = user_id {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    let sql = format!(
        "SELECT t.user_id, coalesce(u.username, ''),
                coalesce(nullif(trim(coalesce(u.full_name, '')), ''), u.username, ''),
                t.work_date, coalesce(t.duration_seconds, 0)
         FROM time_entries t LEFT JOIN users u ON u.id = t.user_id
         WHERE {} ORDER BY t.work_date, t.id",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            text(x, 1)?,
            text(x, 2)?,
            x.get::<_, Date>(3)?,
            x.get::<_, i64>(4)?,
        ))
    })?;
    struct Bucket {
        username: String,
        display_name: String,
        seconds: i64,
    }
    let mut buckets: BTreeMap<(i32, u32, i64), Bucket> = BTreeMap::new();
    for row in rows {
        let (uid, username, display_name, day, seconds) = row?;
        let (year, week, _, _) = rules::iso_week(day);
        let entry = buckets.entry((year, week, uid)).or_insert_with(|| Bucket {
            username: username.clone(),
            display_name: display_name.clone(),
            seconds: 0,
        });
        entry.seconds += seconds;
    }
    let headers = vec![
        "user_id".to_owned(),
        "username".to_owned(),
        "display_name".to_owned(),
        "week_year".to_owned(),
        "week_number".to_owned(),
        "week_start".to_owned(),
        "week_end".to_owned(),
        "total_hours".to_owned(),
        "weekly_threshold".to_owned(),
        "overtime_hours".to_owned(),
        "over_limit".to_owned(),
        "earning_code".to_owned(),
        "regular_hours".to_owned(),
    ];
    let mut tab = Tabular {
        headers,
        rows: Vec::new(),
    };
    for ((year, week, uid), bucket) in buckets {
        let total = rules::hours(bucket.seconds);
        let overtime = total.sub(threshold)?.max(Dec4::ZERO).round_to(2)?;
        let regular = total.min(threshold).round_to(2)?;
        if overages_only && overtime <= Dec4::ZERO {
            continue;
        }
        let monday = rules::iso_week(Date::new(year, 1, 1).unwrap_or(start)).2;
        let _ = monday;
        let (_, _, ws, we) = week_bounds(year, week);
        let earning = if overtime > Dec4::ZERO {
            earning_label
        } else {
            "REG"
        };
        tab.rows.push(vec![
            Value::from(uid),
            Value::String(bucket.username),
            Value::String(bucket.display_name),
            Value::from(year),
            Value::from(week),
            Value::String(ws.to_string()),
            Value::String(we.to_string()),
            dec_num(total),
            dec_num(threshold),
            dec_num(overtime),
            Value::String(if overtime > Dec4::ZERO { "yes" } else { "no" }.to_owned()),
            Value::String(earning.to_owned()),
            dec_num(regular),
        ]);
    }
    Ok((tab, Value::Object(meta)))
}

fn week_bounds(year: i32, week: u32) -> (i32, u32, Date, Date) {
    let monday = chrono::NaiveDate::from_isoywd_opt(year, week, chrono::Weekday::Mon)
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or_default());
    let sunday = monday + chrono::Duration::days(6);
    (
        year,
        week,
        Date::from_chrono(monday),
        Date::from_chrono(sunday),
    )
}

fn attendance_rows(
    r: &Reader,
    start: Date,
    end: Date,
    user_id: Option<i64>,
) -> Result<(Tabular, Value)> {
    let standard_default: Dec4 = r
        .setting::<Dec4>("compliance_standard_daily_hours")
        .unwrap_or_else(|_| Dec4::from_int(8).unwrap_or(Dec4::ZERO));
    let (decree_version, extras): (String, Vec<String>) = r
        .query_row(
            "SELECT compliance_royal_decree_config FROM settings ORDER BY id LIMIT 1",
            [],
            |x| x.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .map(|value| {
            let version = value
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or("pending-2026")
                .to_owned();
            let extras = value
                .get("export_columns_extra")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            (version, extras)
        })
        .unwrap_or_else(|| ("pending-2026".to_owned(), Vec::new()));
    let mut base_headers = vec![
        "user_id",
        "username",
        "display_name",
        "work_date",
        "status",
        "absence_type",
        "time_off_request_id",
        "work_period_starts",
        "work_period_ends",
        "break_starts",
        "break_ends",
        "net_work_hours",
        "break_hours",
        "daily_rest_hours",
        "standard_daily_hours",
        "overtime_hours",
        "correction_count",
        "last_correction_reason",
        "locked",
        "locked_at",
        "has_other_employers",
        "other_employers_note",
        "royal_decree_config_version",
    ];
    for extra in &extras {
        if !base_headers.contains(&extra.as_str()) {
            base_headers.push(extra.as_str());
        }
    }
    let headers: Vec<String> = base_headers.iter().map(|s| (*s).to_owned()).collect();
    let mut rows_out: Vec<Vec<Value>> = Vec::new();
    let mut clauses = vec![
        "d.work_date >= ?1".to_owned(),
        "d.work_date <= ?2".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(uid) = user_id {
        clauses.push("d.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    let sql = format!(
        "SELECT d.id, d.user_id, coalesce(u.username, ''),
                coalesce(nullif(trim(coalesce(u.full_name, '')), ''), u.username, ''),
                d.work_date, d.status, coalesce((SELECT name FROM leave_types WHERE id = d.leave_type_id), ''),
                d.time_off_request_id, coalesce(d.total_work_seconds, 0), coalesce(d.total_break_seconds, 0),
                d.locked_at, coalesce(u.has_other_employers, 0), coalesce(u.other_employers_note, ''),
                u.compliance_standard_daily_hours
         FROM daily_attendance_records d LEFT JOIN users u ON u.id = d.user_id
         WHERE {} ORDER BY d.work_date ASC, d.user_id ASC",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, i64>(1)?,
            text(x, 2)?,
            text(x, 3)?,
            x.get::<_, Date>(4)?,
            text(x, 5)?,
            text(x, 6)?,
            x.get::<_, Option<i64>>(7)?,
            x.get::<_, i64>(8)?,
            x.get::<_, i64>(9)?,
            opt_text(x, 10)?,
            x.get::<_, bool>(11)?,
            text(x, 12)?,
            x.get::<_, Option<Dec4>>(13)?,
        ))
    })?;
    for row in rows {
        let (
            day_id,
            uid,
            username,
            display_name,
            work_date,
            status,
            absence_type,
            time_off_request_id,
            work_seconds,
            break_seconds,
            locked_at,
            has_other_employers,
            other_employers_note,
            user_daily_hours,
        ) = row?;
        let tz = user_zone(r, uid)?;
        let standard = user_daily_hours.unwrap_or(standard_default);
        let periods: Vec<(String, Option<String>)> = {
            let mut pq = r.prepare(
                "SELECT start_time, end_time FROM attendance_work_periods
                 WHERE attendance_day_id = ?1 ORDER BY start_time ASC",
            )?;
            let rows = pq.query_map([day_id], |x| Ok((text(x, 0)?, opt_text(x, 1)?)))?;
            rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
        };
        let breaks: Vec<(String, Option<String>)> = {
            let mut bq = r.prepare(
                "SELECT start_time, end_time FROM attendance_breaks
                 WHERE attendance_day_id = ?1 ORDER BY start_time ASC",
            )?;
            let rows = bq.query_map([day_id], |x| Ok((text(x, 0)?, opt_text(x, 1)?)))?;
            rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
        };
        let corrections: Vec<String> = {
            let mut cq = r.prepare(
                "SELECT reason FROM attendance_corrections WHERE attendance_day_id = ?1
                 ORDER BY created_at DESC",
            )?;
            let rows = cq.query_map([day_id], |x| x.get::<_, String>(0))?;
            rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
        };
        let local = |raw: &str| -> String {
            Instant::parse(raw)
                .map(|i| rules::local_stamp(i, tz))
                .unwrap_or_else(|_| raw.to_owned())
        };
        let work_starts = periods
            .iter()
            .map(|(s, _)| local(s))
            .collect::<Vec<_>>()
            .join("; ");
        let work_ends = periods
            .iter()
            .filter_map(|(_, e)| e.as_deref())
            .map(local)
            .collect::<Vec<_>>()
            .join("; ");
        let break_starts = breaks
            .iter()
            .map(|(s, _)| local(s))
            .collect::<Vec<_>>()
            .join("; ");
        let break_ends = breaks
            .iter()
            .filter_map(|(_, e)| e.as_deref())
            .map(local)
            .collect::<Vec<_>>()
            .join("; ");
        let rest_hours = daily_rest(r, uid, work_date, &periods, tz)?;
        let work_hours = rules::hours(work_seconds);
        let overtime = work_hours.sub(standard)?.max(Dec4::ZERO).round_to(2)?;
        let break_hours = rules::hours(break_seconds);
        let locked_at_text = locked_at.as_deref().map(local).unwrap_or_default();
        let mut row = vec![
            Value::from(uid),
            Value::String(username),
            Value::String(display_name),
            Value::String(work_date.to_string()),
            Value::String(status),
            Value::String(absence_type),
            time_off_request_id.map(Value::from).unwrap_or(Value::Null),
            Value::String(work_starts),
            Value::String(work_ends),
            Value::String(break_starts),
            Value::String(break_ends),
            dec_num(work_hours),
            dec_num(break_hours),
            dec_opt(rest_hours),
            dec_num(standard),
            dec_num(overtime),
            Value::from(corrections.len() as i64),
            Value::String(corrections.first().cloned().unwrap_or_default()),
            Value::String(if locked_at.is_some() { "yes" } else { "no" }.to_owned()),
            Value::String(locked_at_text),
            Value::String(if has_other_employers { "yes" } else { "no" }.to_owned()),
            Value::String(other_employers_note),
            Value::String(decree_version.clone()),
        ];
        for _ in 0..headers.len().saturating_sub(23) {
            row.push(Value::String(String::new()));
        }
        rows_out.push(row);
    }
    Ok((
        Tabular {
            headers,
            rows: rows_out,
        },
        json!({}),
    ))
}

fn user_zone(r: &Reader, user_id: i64) -> Result<Tz> {
    let tz_name: Option<String> = r
        .query_row("SELECT timezone FROM users WHERE id = ?1", [user_id], |x| {
            x.get(0)
        })
        .ok()
        .flatten();
    Ok(match tz_name.as_deref().map(twb_core::time::zone) {
        Some(Ok(tz)) => tz,
        _ => r.office_zone()?,
    })
}

fn daily_rest(
    r: &Reader,
    user_id: i64,
    work_date: Date,
    today_periods: &[(String, Option<String>)],
    tz: Tz,
) -> Result<Option<Dec4>> {
    let prev = work_date.add_days(-1);
    let prev_end: Option<String> = r
        .query_row(
            "SELECT p.end_time FROM attendance_work_periods p
             JOIN daily_attendance_records d ON d.id = p.attendance_day_id
             WHERE d.user_id = ?1 AND d.work_date = ?2 AND p.end_time IS NOT NULL
             ORDER BY p.end_time DESC LIMIT 1",
            params![user_id, prev],
            |x| x.get(0),
        )
        .ok()
        .flatten();
    let Some(prev_end) = prev_end else {
        return Ok(None);
    };
    let Some(today_start) = today_periods.first().map(|(s, _)| s.clone()) else {
        return Ok(None);
    };
    let Ok(end) = Instant::parse(&prev_end) else {
        return Ok(None);
    };
    let Ok(begin) = Instant::parse(&today_start) else {
        return Ok(None);
    };
    let seconds = begin.seconds_since(end);
    let _ = tz;
    Ok(Some(signed_hours(seconds)?))
}

// ---------------------------------------------------------------------------
// Audit events CSV
// ---------------------------------------------------------------------------

pub fn audit_events_csv(
    r: &Reader,
    user: &User,
    start: Option<Date>,
    end: Option<Date>,
    requested_user: Option<i64>,
) -> Result<Vec<u8>> {
    if !twb_approvals::store::is_approver(r, user)? {
        return Err(Error::forbidden());
    }
    let user_id = if user.is_admin {
        requested_user
    } else {
        Some(user.id)
    };
    let tz = r.office_zone()?;
    let mut clauses: Vec<String> = vec!["(twb_lower(entity_type) LIKE '%timeentry%' OR twb_lower(entity_type) LIKE '%time_entry%'
        OR twb_lower(entity_type) LIKE '%timesheet%' OR twb_lower(entity_type) LIKE '%attendance%'
        OR twb_lower(entity_type) IN ('time_entry', 'time_entry_approval', 'timesheet_period', 'workday_session',
            'attendance_correction', 'daily_attendance_record', 'attendance_work_period', 'attendance_break',
            'attendance_work_periods', 'attendance_breaks'))"
        .to_owned()];
    let mut values: Vec<twb_core::rusqlite::types::Value> = Vec::new();
    if let Some(uid) = user_id {
        clauses.push("user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    }
    if let Some(start) = start {
        let at = Instant::from_local(
            start,
            chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default(),
            tz,
        )?;
        clauses.push("created_at >= ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Text(at.to_string()));
    }
    if let Some(end) = end {
        let next = end.add_days(1);
        let at = Instant::from_local(
            next,
            chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default(),
            tz,
        )?;
        clauses.push("created_at < ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Text(at.to_string()));
    }
    let sql = format!(
        "SELECT id, created_at, user_id, action, entity_type, entity_id, entity_name, change_description, reason
         FROM audit_logs WHERE {} ORDER BY created_at DESC LIMIT 5000",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
        Ok((
            x.get::<_, i64>(0)?,
            text(x, 1)?,
            x.get::<_, Option<i64>>(2)?,
            text(x, 3)?,
            text(x, 4)?,
            x.get::<_, i64>(5)?,
            opt_text(x, 6)?,
            opt_text(x, 7)?,
            opt_text(x, 8)?,
        ))
    })?;
    let mut out = String::from(
        "id,created_at,user_id,action,entity_type,entity_id,entity_name,change_description,reason\r\n",
    );
    for row in rows {
        let (id, created_at, uid, action, entity_type, entity_id, entity_name, description, reason) =
            row?;
        let local_created = Instant::parse(&created_at)
            .map(|i| rules::local_stamp(i, tz))
            .unwrap_or(created_at);
        let cells = [
            id.to_string(),
            local_created,
            uid.map(|v| v.to_string()).unwrap_or_default(),
            action,
            entity_type,
            entity_id.to_string(),
            entity_name.unwrap_or_default(),
            description.unwrap_or_default(),
            reason.unwrap_or_default(),
        ];
        let line = cells
            .iter()
            .map(|c| csv_cell(c, ','))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&line);
        out.push_str("\r\n");
    }
    Ok(out.into_bytes())
}

/// The old `export_rows` for one preset: rows and metadata, used by the API and the CSV file.
pub fn labor_export(
    r: &Reader,
    preset_id: &str,
    start: Date,
    end: Date,
    user_id: Option<i64>,
    weekly_threshold: Option<&str>,
    overages_only: bool,
) -> Result<(Tabular, Value)> {
    labor_compliance(
        r,
        preset_id,
        start,
        end,
        user_id,
        weekly_threshold,
        overages_only,
    )
}
