//! Reading the reports from the tables of the program. Read only, except saved views and share links
//! of a report (the reports area writes those two tables of the report views; see SHARED in the report).

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{params, params_from_iter};
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, User};
use twb_prices::{PriceQuery, money};

use crate::rules::{self, AgingBucket};

fn value(text: &str) -> Sql {
    Sql::Text(text.to_owned())
}

/// True when the person sees the time of the whole office (the old `can_view_all`).
pub fn can_view_all(user: &User) -> bool {
    user.is_admin || user.can("view_all_time_entries") || user.can("view_all_reports")
}

/// A person limited to some projects (a subcontractor or a client portal user).
pub fn restricted(user: &User) -> bool {
    user.roles.iter().any(|r| r == "subcontractor")
        || (user.client_portal_enabled && user.client_id.is_some())
}

/// The project condition for a restricted person (a subcontractor or a client portal user).
pub fn restricted_projects(r: &Reader, user: &User, column: &'static str) -> Result<String> {
    if restricted(user) {
        Ok(user.scope(r)?.projects(column))
    } else {
        Ok("1=1".to_owned())
    }
}

/// The condition on `t` for the entries this person may see.
pub fn entry_scope(r: &Reader, user: &User, all: bool) -> Result<String> {
    let mut parts = vec!["t.end_time IS NOT NULL".to_owned()];
    if all {
        parts.push("1=1".to_owned());
    } else {
        parts.push(format!("t.user_id = {}", user.id));
    }
    if restricted(user) {
        let scope = user.scope(r)?;
        parts.push(scope.projects("t.project_id"));
    }
    Ok(parts.join(" AND "))
}

// ---------------------------------------------------------------------------------------------
// Choices of the filters
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Choice {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskChoice {
    pub id: i64,
    pub name: String,
    pub project_id: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportOptions {
    pub clients: Vec<Choice>,
    pub projects: Vec<Choice>,
    pub users: Vec<Choice>,
    pub tasks: Vec<TaskChoice>,
    pub currencies: Vec<String>,
    pub default_currency: String,
    pub today: Date,
    pub default_start: Date,
    pub default_end: Date,
    pub can_view_all: bool,
    pub is_admin: bool,
    pub can_see_prices: bool,
    pub can_see_costs: bool,
}

pub fn options(r: &Reader, user: &User) -> Result<ReportOptions> {
    let scope = user.scope(r)?;
    let mut q = r.prepare(&format!(
        "SELECT id, name FROM clients WHERE {} ORDER BY name",
        scope.clients("id")
    ))?;
    let clients = q
        .query_map([], |x| {
            Ok(Choice {
                id: x.get(0)?,
                name: x.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut q = r.prepare(&format!(
        "SELECT id, name FROM projects WHERE status = 'active' AND {} ORDER BY name",
        scope.projects("id")
    ))?;
    let projects = q
        .query_map([], |x| {
            Ok(Choice {
                id: x.get(0)?,
                name: x.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let users = if can_view_all(user) {
        let mut q = r.prepare(
            "SELECT id, coalesce(nullif(trim(full_name), ''), username) FROM users WHERE is_active = 1 ORDER BY username",
        )?;
        q.query_map([], |x| {
            Ok(Choice {
                id: x.get(0)?,
                name: x.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?
    } else {
        Vec::new()
    };
    let mut q = r.prepare(&format!(
        "SELECT id, name, project_id FROM tasks WHERE {} ORDER BY name",
        scope.projects("project_id")
    ))?;
    let tasks = q
        .query_map([], |x| {
            Ok(TaskChoice {
                id: x.get(0)?,
                name: x.get(1)?,
                project_id: x.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let currencies = twb_prices::fx::choices(r, &[])?;
    let today = r.today_for(user)?;
    Ok(ReportOptions {
        clients,
        projects,
        users,
        tasks,
        currencies,
        default_currency: twb_prices::office_currency(r)?,
        today,
        default_start: today.add_days(-rules::DEFAULT_DAYS),
        default_end: today,
        can_view_all: can_view_all(user),
        is_admin: user.is_admin,
        can_see_prices: user.see_prices(),
        can_see_costs: user.see_costs(),
    })
}

// ---------------------------------------------------------------------------------------------
// The four reports of the plan
// ---------------------------------------------------------------------------------------------

/// The filters of the time report (line 75).
#[derive(Debug, Clone)]
pub struct TimeFilters {
    pub start: Date,
    pub end: Date,
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub user_id: Option<i64>,
    pub group_by: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeReportRow {
    pub key: Option<i64>,
    pub name: String,
    pub currency: String,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub non_billable_hours: Dec4,
    pub billable_amount: Dec4,
    pub entry_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CurrencyTotal {
    pub currency: String,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub billable_amount: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeReport {
    pub group_by: String,
    pub start_date: Date,
    pub end_date: Date,
    pub rows: Vec<TimeReportRow>,
    pub totals: Vec<CurrencyTotal>,
    pub total_hours: Dec4,
    pub billable_hours: Dec4,
    pub non_billable_hours: Dec4,
    pub entry_count: i64,
}

struct EntryLine {
    id: i64,
    user_id: i64,
    project_id: Option<i64>,
    client_id: Option<i64>,
    /// The client of the hour, or else the client of its project (the row of the client report).
    shown_client_id: Option<i64>,
    task_id: Option<i64>,
    work_date: Date,
    seconds: i64,
    billable: bool,
    project_billable: bool,
    project_name: Option<String>,
    client_name: Option<String>,
    task_name: Option<String>,
    user_name: String,
}

fn line_filter(r: &Reader, user: &User, f: &TimeFilters) -> Result<(String, Vec<Sql>)> {
    let all = can_view_all(user);
    let mut cond = entry_scope(r, user, all)?;
    let mut values = Vec::new();
    cond.push_str(" AND t.work_date BETWEEN ? AND ?");
    values.push(value(&f.start.to_string()));
    values.push(value(&f.end.to_string()));
    if let Some(id) = f.client_id {
        cond.push_str(" AND coalesce(t.client_id, (SELECT client_id FROM projects WHERE id = t.project_id)) = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.project_id {
        cond.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.task_id {
        cond.push_str(" AND t.task_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.user_id {
        cond.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(id));
    }
    Ok((cond, values))
}

fn load_lines(r: &Reader, cond: &str, values: &[Sql]) -> Result<Vec<EntryLine>> {
    let sql = format!(
        "SELECT t.id, t.user_id, t.project_id, t.client_id, t.task_id, t.work_date, coalesce(t.duration_seconds, 0),
                t.billable, coalesce(p.billable, 1), p.name, c.name, k.name,
                coalesce(nullif(trim(u.full_name), ''), u.username),
                coalesce(t.client_id, p.client_id)
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN tasks k ON k.id = t.task_id
         LEFT JOIN users u ON u.id = t.user_id
         WHERE {cond} ORDER BY t.work_date, t.start_time, t.id"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(values), |x| {
        Ok(EntryLine {
            id: x.get(0)?,
            user_id: x.get(1)?,
            project_id: x.get(2)?,
            client_id: x.get(3)?,
            task_id: x.get(4)?,
            work_date: x.get(5)?,
            seconds: x.get(6)?,
            billable: x.get(7)?,
            project_billable: x.get(8)?,
            project_name: x.get(9)?,
            client_name: x.get(10)?,
            task_name: x.get(11)?,
            user_name: x.get(12)?,
            shown_client_id: x.get(13)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The money of the billable hours of a set of lines, with the same prices as the bills.
pub fn money_of_lines_pub(r: &Reader, cond: &str, values: &[Sql]) -> Result<HashMap<i64, Dec4>> {
    money_of_lines(r, cond, values)
}

fn money_of_lines(r: &Reader, cond: &str, values: &[Sql]) -> Result<HashMap<i64, Dec4>> {
    let rows = money::billable_money(r, cond, values, false)?;
    let mut out = HashMap::new();
    for e in rows {
        out.insert(e.id, e.amount);
    }
    Ok(out)
}

fn currency_of(r: &Reader, e: &EntryLine) -> Result<String> {
    let q = PriceQuery {
        user_id: e.user_id,
        project_id: e.project_id,
        client_id: e.client_id,
        task_id: e.task_id,
        work_date: e.work_date,
    };
    Ok(twb_prices::price_for(r, &q)?.currency)
}

/// The time report (line 75), grouped by client, project, task or person.
pub fn time_report(r: &Reader, user: &User, f: &TimeFilters) -> Result<TimeReport> {
    let group_by = match f.group_by.as_str() {
        "client" | "project" | "task" | "person" | "user" => {
            if f.group_by == "user" {
                "person"
            } else {
                f.group_by.as_str()
            }
        }
        "" => "project",
        _ => {
            return Err(Error::field(
                "group_by",
                "Choose client, project, task or person.",
            ));
        }
    };
    let all = can_view_all(user);
    if let Some(id) = f.user_id
        && !all
        && id != user.id
    {
        return Err(Error::forbidden());
    }
    let (cond, values) = line_filter(r, user, f)?;
    let lines = load_lines(r, &cond, &values)?;
    let money_by_entry = money_of_lines(r, &cond, &values)?;

    struct Acc {
        name: String,
        seconds: i64,
        billable_seconds: i64,
        amount: Dec4,
        count: i64,
    }
    let mut groups: BTreeMap<((Option<i64>, String), String), Acc> = BTreeMap::new();
    let mut total_seconds = 0i64;
    let mut total_billable_seconds = 0i64;
    for e in &lines {
        let (key, name) = match group_by {
            "client" => (
                e.shown_client_id,
                e.client_name.clone().unwrap_or_else(|| "No client".into()),
            ),
            "project" => (
                e.project_id,
                e.project_name
                    .clone()
                    .unwrap_or_else(|| "No project".into()),
            ),
            "task" => (
                e.task_id,
                e.task_name.clone().unwrap_or_else(|| "No task".into()),
            ),
            _ => (Some(e.user_id), e.user_name.clone()),
        };
        let currency = currency_of(r, e)?;
        let acc = groups
            .entry(((key, name.clone()), currency))
            .or_insert_with(|| Acc {
                name,
                seconds: 0,
                billable_seconds: 0,
                amount: Dec4::ZERO,
                count: 0,
            });
        acc.seconds += e.seconds;
        let billable = e.billable && e.project_billable;
        if billable {
            acc.billable_seconds += e.seconds;
            total_billable_seconds += e.seconds;
        }
        if let Some(amount) = money_by_entry.get(&e.id) {
            acc.amount = acc.amount.add(*amount)?;
        }
        acc.count += 1;
        total_seconds += e.seconds;
    }
    let mut rows = Vec::new();
    let mut by_currency: BTreeMap<String, (i64, i64, Dec4)> = BTreeMap::new();
    for (((key, _), currency), acc) in groups {
        let total_hours = rules::hours(acc.seconds)?;
        let billable_hours = rules::hours(acc.billable_seconds)?;
        let amount = acc.amount.round_to(2)?;
        let t = by_currency
            .entry(currency.clone())
            .or_insert((0, 0, Dec4::ZERO));
        t.0 += acc.seconds;
        t.1 += acc.billable_seconds;
        t.2 = t.2.add(acc.amount)?;
        rows.push(TimeReportRow {
            key,
            name: acc.name,
            currency,
            total_hours,
            billable_hours,
            non_billable_hours: total_hours.sub(billable_hours)?,
            billable_amount: amount,
            entry_count: acc.count,
        });
    }
    rows.sort_by(|a, b| {
        b.total_hours
            .raw()
            .cmp(&a.total_hours.raw())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.currency.cmp(&b.currency))
    });
    let totals = by_currency
        .into_iter()
        .map(|(currency, (seconds, billable, amount))| {
            let total_hours = rules::hours(seconds)?;
            let billable_hours = rules::hours(billable)?;
            Ok(CurrencyTotal {
                currency,
                total_hours,
                billable_hours,
                billable_amount: amount.round_to(2)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let total_hours = rules::hours(total_seconds)?;
    let billable_hours = rules::hours(total_billable_seconds)?;
    Ok(TimeReport {
        group_by: group_by.to_owned(),
        start_date: f.start,
        end_date: f.end,
        rows,
        totals,
        total_hours,
        billable_hours,
        non_billable_hours: total_hours.sub(billable_hours)?,
        entry_count: lines.len() as i64,
    })
}

/// The filters of the uninvoiced report (line 78).
#[derive(Debug, Clone)]
pub struct UninvoicedFilters {
    pub start: Option<Date>,
    pub end: Option<Date>,
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UninvoicedEntry {
    pub id: i64,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub user_id: i64,
    pub user_name: String,
    pub project_id: Option<i64>,
    pub project_name: String,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub notes: Option<String>,
    pub hours: Dec4,
    pub hourly_rate: Dec4,
    pub amount: Dec4,
    pub pending_approval: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UninvoicedProject {
    pub project_id: Option<i64>,
    pub project_name: String,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub entry_count: i64,
    pub hours: Dec4,
    pub hourly_rate: Dec4,
    pub amount: Dec4,
    pub entry_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UninvoicedReport {
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub projects: Vec<UninvoicedProject>,
    pub entries: Vec<UninvoicedEntry>,
    pub total_hours: Dec4,
    pub total_amount: Dec4,
    pub currency: String,
    pub pending_approval_entry_ids: Vec<i64>,
    pub warning: Option<String>,
}

/// SQL of the entries that no bill holds yet (the old `unbilled_query`).
const UNBILLED: &str = "t.billable = 1 AND t.end_time IS NOT NULL AND t.paid = 0
    AND NOT EXISTS (SELECT 1 FROM invoice_time_links l WHERE l.time_entry_id = t.id AND l.released_at IS NULL)
    AND (t.project_id IS NULL OR NOT EXISTS (SELECT 1 FROM projects fp WHERE fp.id = t.project_id AND fp.is_fixed_fee = 1))";

struct UninvoicedRaw {
    id: i64,
    work_date: Date,
    start_time: Instant,
    end_time: Option<Instant>,
    user_id: i64,
    user_name: String,
    project_id: Option<i64>,
    project_name: Option<String>,
    task_id: Option<i64>,
    task_name: Option<String>,
    client_id: Option<i64>,
    client_name: Option<String>,
    notes: Option<String>,
    seconds: i64,
    rate: Dec4,
    amount: Dec4,
    /// The exact line amount (four decimals) for the project total, rounded once at the end.
    exact_amount: Dec4,
    pending: bool,
}

/// Work that is not on a bill yet: billable, finished, unpaid, no active link, not covered by a fixed fee.
pub fn uninvoiced(r: &Reader, f: &UninvoicedFilters) -> Result<UninvoicedReport> {
    let currency = twb_prices::office_currency(r)?;
    let places = twb_core::currency_decimals(&currency);
    let mut sql = format!(
        "SELECT t.id, t.work_date, t.start_time, t.end_time, t.user_id,
                coalesce(nullif(trim(u.full_name), ''), u.username),
                t.project_id, p.name, t.task_id, k.name, coalesce(t.client_id, p.client_id), c.name,
                t.notes, coalesce(t.duration_seconds, 0), t.billable_rate,
                EXISTS (SELECT 1 FROM time_entry_approvals a WHERE a.time_entry_id = t.id AND a.status = 'pending')
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = coalesce(t.client_id, p.client_id)
         LEFT JOIN tasks k ON k.id = t.task_id
         LEFT JOIN users u ON u.id = t.user_id
         WHERE {UNBILLED}"
    );
    let mut values = Vec::new();
    if let Some(start) = f.start {
        sql.push_str(" AND t.work_date >= ?");
        values.push(value(&start.to_string()));
    }
    if let Some(end) = f.end {
        sql.push_str(" AND t.work_date <= ?");
        values.push(value(&end.to_string()));
    }
    if let Some(id) = f.project_id {
        sql.push_str(" AND t.project_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(id) = f.client_id {
        sql.push_str(" AND coalesce(t.client_id, p.client_id) = ?");
        values.push(Sql::Integer(id));
    }
    sql.push_str(" ORDER BY t.start_time, t.id");
    let mut q = r.prepare(&sql)?;
    let raw_rows = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, Date>(1)?,
                x.get::<_, Instant>(2)?,
                x.get::<_, Option<Instant>>(3)?,
                x.get::<_, i64>(4)?,
                x.get::<_, String>(5)?,
                x.get::<_, Option<i64>>(6)?,
                x.get::<_, Option<String>>(7)?,
                x.get::<_, Option<i64>>(8)?,
                x.get::<_, Option<String>>(9)?,
                x.get::<_, Option<i64>>(10)?,
                x.get::<_, Option<String>>(11)?,
                x.get::<_, Option<String>>(12)?,
                x.get::<_, i64>(13)?,
                x.get::<_, Option<Dec4>>(14)?,
                x.get::<_, bool>(15)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut entries = Vec::with_capacity(raw_rows.len());
    let mut raws = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        let (
            id,
            work_date,
            start_time,
            end_time,
            user_id,
            user_name,
            project_id,
            project_name,
            task_id,
            task_name,
            client_id,
            client_name,
            notes,
            seconds,
            saved_rate,
            pending,
        ) = row;
        let price_q = PriceQuery {
            user_id,
            project_id,
            client_id,
            task_id,
            work_date,
        };
        let rate = twb_prices::entry_rate(r, saved_rate, &price_q)?.unwrap_or(Dec4::ZERO);
        let exact_hours = Dec4::hours_from_seconds(seconds.max(0))?;
        let amount = exact_hours.mul_round(rate, places)?;
        let exact_amount = exact_hours.mul_round(rate, 4)?;
        raws.push(UninvoicedRaw {
            id,
            work_date,
            start_time,
            end_time,
            user_id,
            user_name: user_name.clone(),
            project_id,
            project_name: project_name.clone(),
            task_id,
            task_name: task_name.clone(),
            client_id,
            client_name: client_name.clone(),
            notes: notes.clone(),
            seconds,
            rate,
            amount,
            exact_amount,
            pending,
        });
    }
    for e in &raws {
        entries.push(UninvoicedEntry {
            id: e.id,
            work_date: e.work_date,
            start_time: e.start_time,
            end_time: e.end_time,
            user_id: e.user_id,
            user_name: e.user_name.clone(),
            project_id: e.project_id,
            project_name: e
                .project_name
                .clone()
                .unwrap_or_else(|| "No project".into()),
            task_id: e.task_id,
            task_name: e.task_name.clone(),
            client_id: e.client_id,
            client_name: e.client_name.clone(),
            notes: e.notes.clone(),
            hours: rules::hours(e.seconds)?,
            hourly_rate: e.rate,
            amount: e.amount,
            pending_approval: e.pending,
        });
    }
    // One row per project; hours without a project are one row per client.
    struct Acc {
        entry_ids: Vec<i64>,
        seconds: i64,
        hours: Dec4,
        exact_amount: Dec4,
        rates: Vec<Dec4>,
        client_id: Option<i64>,
        client_name: Option<String>,
        project_name: String,
    }
    let mut by_project: BTreeMap<(Option<i64>, Option<i64>), Acc> = BTreeMap::new();
    for e in &raws {
        let key = (
            e.project_id,
            if e.project_id.is_none() {
                e.client_id
            } else {
                None
            },
        );
        let acc = by_project.entry(key).or_insert_with(|| Acc {
            entry_ids: Vec::new(),
            seconds: 0,
            hours: Dec4::ZERO,
            exact_amount: Dec4::ZERO,
            rates: Vec::new(),
            client_id: e.client_id,
            client_name: e.client_name.clone(),
            project_name: e
                .project_name
                .clone()
                .unwrap_or_else(|| "No project".into()),
        });
        acc.entry_ids.push(e.id);
        acc.seconds += e.seconds;
        acc.hours = acc.hours.add(rules::hours(e.seconds)?)?;
        acc.exact_amount = acc.exact_amount.add(e.exact_amount)?;
        if !acc.rates.contains(&e.rate) {
            acc.rates.push(e.rate);
        }
    }
    let mut projects = Vec::new();
    let mut total_amount = Dec4::ZERO;
    let mut total_hours = Dec4::ZERO;
    for ((project_id, _), acc) in by_project {
        let hours = acc.hours.round_to(2)?;
        // Round once for the project line, after the exact amounts of its entries.
        let amount = acc.exact_amount.round_to(places)?;
        let rate = if acc.rates.len() == 1 {
            acc.rates[0]
        } else if acc.hours > Dec4::ZERO {
            acc.exact_amount.div_to(acc.hours, places)?
        } else {
            Dec4::ZERO
        };
        total_hours = total_hours.add(hours)?;
        total_amount = total_amount.add(amount)?;
        projects.push(UninvoicedProject {
            project_id,
            project_name: acc.project_name,
            client_id: acc.client_id,
            client_name: acc.client_name,
            entry_count: acc.entry_ids.len() as i64,
            hours,
            hourly_rate: rate,
            amount,
            entry_ids: acc.entry_ids,
        });
    }
    let pending: Vec<i64> = raws.iter().filter(|e| e.pending).map(|e| e.id).collect();
    let warning = if pending.is_empty() {
        None
    } else {
        Some(format!(
            "{} unbilled time {} pending approval and should be confirmed before invoicing.",
            pending.len(),
            if pending.len() == 1 {
                "entry has"
            } else {
                "entries have"
            }
        ))
    };
    Ok(UninvoicedReport {
        start_date: f.start,
        end_date: f.end,
        projects,
        entries,
        total_hours: total_hours.round_to(2)?,
        total_amount: total_amount.round_to(places)?,
        currency,
        pending_approval_entry_ids: pending,
        warning,
    })
}

/// The filters of the receivables aging report (line 71).
#[derive(Debug, Clone)]
pub struct ReceivablesFilters {
    pub as_of: Date,
    pub client_id: Option<i64>,
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReceivablesRow {
    pub client_id: i64,
    pub client_name: String,
    pub currency: String,
    pub not_due_amount: Dec4,
    pub days_1_30_amount: Dec4,
    pub days_31_60_amount: Dec4,
    pub days_61_90_amount: Dec4,
    pub over_90_amount: Dec4,
    pub total_open_amount: Dec4,
    pub invoice_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReceivablesCurrencyTotal {
    pub currency: String,
    pub not_due_amount: Dec4,
    pub days_1_30_amount: Dec4,
    pub days_31_60_amount: Dec4,
    pub days_61_90_amount: Dec4,
    pub over_90_amount: Dec4,
    pub total_open_amount: Dec4,
    pub invoice_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReceivablesInvoice {
    pub id: i64,
    pub invoice_number: String,
    pub client_id: i64,
    pub client_name: String,
    pub issue_date: Date,
    pub due_date: Date,
    pub currency: String,
    pub total_amount: Dec4,
    pub paid_amount: Dec4,
    pub credited_amount: Dec4,
    pub open_amount: Dec4,
    pub age_days: i64,
    pub bucket: AgingBucket,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReceivablesReport {
    pub as_of: Date,
    pub rows: Vec<ReceivablesRow>,
    pub totals: Vec<ReceivablesCurrencyTotal>,
    pub invoices: Vec<ReceivablesInvoice>,
    /// The sum when all open bills are in one currency; `None` when there are several currencies.
    pub total_open_amount: Option<Dec4>,
    pub currencies: Vec<String>,
}

fn add_bucket(row: &mut ReceivablesRow, bucket: AgingBucket, amount: Dec4) -> Result<()> {
    match bucket {
        AgingBucket::NotDue => row.not_due_amount = row.not_due_amount.add(amount)?,
        AgingBucket::Days1To30 => row.days_1_30_amount = row.days_1_30_amount.add(amount)?,
        AgingBucket::Days31To60 => row.days_31_60_amount = row.days_31_60_amount.add(amount)?,
        AgingBucket::Days61To90 => row.days_61_90_amount = row.days_61_90_amount.add(amount)?,
        AgingBucket::Over90 => row.over_90_amount = row.over_90_amount.add(amount)?,
    }
    row.total_open_amount = row.total_open_amount.add(amount)?;
    Ok(())
}

fn add_bucket_total(
    row: &mut ReceivablesCurrencyTotal,
    bucket: AgingBucket,
    amount: Dec4,
) -> Result<()> {
    match bucket {
        AgingBucket::NotDue => row.not_due_amount = row.not_due_amount.add(amount)?,
        AgingBucket::Days1To30 => row.days_1_30_amount = row.days_1_30_amount.add(amount)?,
        AgingBucket::Days31To60 => row.days_31_60_amount = row.days_31_60_amount.add(amount)?,
        AgingBucket::Days61To90 => row.days_61_90_amount = row.days_61_90_amount.add(amount)?,
        AgingBucket::Over90 => row.over_90_amount = row.over_90_amount.add(amount)?,
    }
    row.total_open_amount = row.total_open_amount.add(amount)?;
    Ok(())
}

/// Who owes money, and how old the debt is, per client and currency on a date.
pub fn receivables(r: &Reader, f: &ReceivablesFilters) -> Result<ReceivablesReport> {
    let mut sql = "SELECT i.id, i.invoice_number, i.client_id, c.name, i.issue_date, i.due_date, i.currency_code,
                          i.total_amount, i.late_fee_amount, i.amount_paid, i.payment_date, i.status,
                          coalesce((SELECT sum(cn.total_amount) FROM credit_notes cn
                             WHERE cn.invoice_id = i.id AND cn.status <> 'cancelled'
                               AND coalesce(cn.issue_date, substr(cn.created_at, 1, 10)) <= ?1), 0) AS credited,
                          coalesce((SELECT sum(p.amount) FROM payments p
                             WHERE p.invoice_id = i.id AND p.status = 'completed' AND p.payment_date <= ?1), 0) AS paid_to_date,
                          (SELECT count(*) FROM payments p WHERE p.invoice_id = i.id AND p.status = 'completed') AS payment_rows
                   FROM invoices i JOIN clients c ON c.id = i.client_id
                   WHERE i.status NOT IN ('draft', 'cancelled', 'written_off') AND i.issue_date <= ?1"
        .to_owned();
    let mut values = vec![value(&f.as_of.to_string())];
    if let Some(id) = f.client_id {
        sql.push_str(" AND i.client_id = ?");
        values.push(Sql::Integer(id));
    }
    if let Some(code) = f
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        sql.push_str(" AND upper(i.currency_code) = ?");
        values.push(value(&code.to_ascii_uppercase()));
    }
    sql.push_str(" ORDER BY i.due_date, i.id");
    let mut q = r.prepare(&sql)?;
    let raw = q
        .query_map(params_from_iter(&values), |x| {
            Ok((
                x.get::<_, i64>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, i64>(2)?,
                x.get::<_, String>(3)?,
                x.get::<_, Date>(4)?,
                x.get::<_, Date>(5)?,
                x.get::<_, String>(6)?,
                x.get::<_, Dec4>(7)?,
                x.get::<_, Dec4>(8)?,
                x.get::<_, Dec4>(9)?,
                x.get::<_, Option<Date>>(10)?,
                x.get::<_, String>(11)?,
                x.get::<_, Dec4>(12)?,
                x.get::<_, Dec4>(13)?,
                x.get::<_, i64>(14)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut rows: BTreeMap<(i64, String), ReceivablesRow> = BTreeMap::new();
    let mut totals: BTreeMap<String, ReceivablesCurrencyTotal> = BTreeMap::new();
    let mut invoices = Vec::new();
    for row in raw {
        let (
            id,
            number,
            client_id,
            client_name,
            issue_date,
            due_date,
            currency,
            total,
            late_fee,
            amount_paid,
            payment_date,
            status,
            credited,
            paid_to_date,
            payment_rows,
        ) = row;
        let currency = {
            let c = currency.trim().to_ascii_uppercase();
            if c.is_empty() {
                twb_prices::office_currency(r)?
            } else {
                c
            }
        };
        let paid = if payment_rows > 0 {
            paid_to_date
        } else if payment_date.is_some_and(|d| d <= f.as_of) {
            amount_paid
        } else {
            Dec4::ZERO
        };
        let open = twb_bills::math::open_amount(total, late_fee, paid, credited)?;
        let owed = twb_bills::math::owed(status.as_str().into_status()?, open, paid);
        if owed <= Dec4::ZERO {
            continue;
        }
        let days = rules::age_days(due_date, f.as_of);
        let bucket = rules::aging_bucket(days);
        let row_key = (client_id, currency.clone());
        let entry = rows.entry(row_key).or_insert_with(|| ReceivablesRow {
            client_id,
            client_name: client_name.clone(),
            currency: currency.clone(),
            not_due_amount: Dec4::ZERO,
            days_1_30_amount: Dec4::ZERO,
            days_31_60_amount: Dec4::ZERO,
            days_61_90_amount: Dec4::ZERO,
            over_90_amount: Dec4::ZERO,
            total_open_amount: Dec4::ZERO,
            invoice_count: 0,
        });
        add_bucket(entry, bucket, owed)?;
        entry.invoice_count += 1;
        let total_row =
            totals
                .entry(currency.clone())
                .or_insert_with(|| ReceivablesCurrencyTotal {
                    currency: currency.clone(),
                    not_due_amount: Dec4::ZERO,
                    days_1_30_amount: Dec4::ZERO,
                    days_31_60_amount: Dec4::ZERO,
                    days_61_90_amount: Dec4::ZERO,
                    over_90_amount: Dec4::ZERO,
                    total_open_amount: Dec4::ZERO,
                    invoice_count: 0,
                });
        add_bucket_total(total_row, bucket, owed)?;
        total_row.invoice_count += 1;
        invoices.push(ReceivablesInvoice {
            id,
            invoice_number: number,
            client_id,
            client_name,
            issue_date,
            due_date,
            currency,
            total_amount: total,
            paid_amount: paid,
            credited_amount: credited,
            open_amount: owed.round_to(2)?,
            age_days: days,
            bucket,
        });
    }
    let mut rows: Vec<ReceivablesRow> = rows.into_values().collect();
    for row in &mut rows {
        row.not_due_amount = row.not_due_amount.round_to(2)?;
        row.days_1_30_amount = row.days_1_30_amount.round_to(2)?;
        row.days_31_60_amount = row.days_31_60_amount.round_to(2)?;
        row.days_61_90_amount = row.days_61_90_amount.round_to(2)?;
        row.over_90_amount = row.over_90_amount.round_to(2)?;
        row.total_open_amount = row.total_open_amount.round_to(2)?;
    }
    rows.sort_by(|a, b| {
        b.total_open_amount
            .raw()
            .cmp(&a.total_open_amount.raw())
            .then_with(|| {
                a.client_name
                    .to_lowercase()
                    .cmp(&b.client_name.to_lowercase())
            })
            .then_with(|| a.currency.cmp(&b.currency))
    });
    let mut totals: Vec<ReceivablesCurrencyTotal> = totals.into_values().collect();
    let mut grand = Dec4::ZERO;
    for t in &mut totals {
        grand = grand.add(t.total_open_amount)?;
        t.not_due_amount = t.not_due_amount.round_to(2)?;
        t.days_1_30_amount = t.days_1_30_amount.round_to(2)?;
        t.days_31_60_amount = t.days_31_60_amount.round_to(2)?;
        t.days_61_90_amount = t.days_61_90_amount.round_to(2)?;
        t.over_90_amount = t.over_90_amount.round_to(2)?;
        t.total_open_amount = t.total_open_amount.round_to(2)?;
    }
    let currencies: Vec<String> = totals.iter().map(|t| t.currency.clone()).collect();
    Ok(ReceivablesReport {
        as_of: f.as_of,
        rows,
        totals,
        invoices,
        total_open_amount: if currencies.len() == 1 {
            Some(grand.round_to(2)?)
        } else {
            None
        },
        currencies,
    })
}

// A small helper to read the status of a bill.
trait StatusText {
    fn into_status(self) -> Result<twb_bills::math::Status>;
}
impl StatusText for &str {
    fn into_status(self) -> Result<twb_bills::math::Status> {
        twb_bills::math::Status::parse(self)
            .ok_or_else(|| Error::internal(format!("unknown bill status {self}")))
    }
}

/// The filters of the profitability report (line 80).
#[derive(Debug, Clone)]
pub struct ProfitFilters {
    pub start: Date,
    pub end: Date,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProfitRow {
    pub project_id: Option<i64>,
    pub project_name: String,
    pub revenue: Dec4,
    pub revenue_currency: Option<String>,
    pub revenue_mixed_currencies: bool,
    pub work_value: Dec4,
    pub labor_cost: Dec4,
    pub expenses: Dec4,
    pub expenses_currency: Option<String>,
    pub expenses_mixed_currencies: bool,
    pub project_costs: Dec4,
    pub project_costs_currency: Option<String>,
    pub project_costs_mixed_currencies: bool,
    pub total_cost: Option<Dec4>,
    pub margin: Option<Dec4>,
    pub margin_currency: Option<String>,
    pub margin_percent: Option<Dec4>,
    pub mixed_currencies: bool,
    pub unknown_cost_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProfitTotals {
    pub work_value: Option<Dec4>,
    pub revenue: Option<Dec4>,
    pub labor_cost: Option<Dec4>,
    pub expenses: Option<Dec4>,
    pub project_costs: Option<Dec4>,
    pub total_cost: Option<Dec4>,
    pub margin: Option<Dec4>,
    pub margin_percent: Option<Dec4>,
    pub unknown_cost_hours: Dec4,
    pub work_value_currency: Option<String>,
    pub revenue_currency: Option<String>,
    pub labor_cost_currency: Option<String>,
    pub expenses_currency: Option<String>,
    pub project_costs_currency: Option<String>,
    pub margin_currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProfitReport {
    pub rows: Vec<ProfitRow>,
    pub totals: ProfitTotals,
    pub unknown_cost_hours: Dec4,
    pub mixed_currency: bool,
    pub currencies: Vec<String>,
    pub default_currency: String,
    pub start_date: Date,
    pub end_date: Date,
}

fn norm_currency(code: &str) -> String {
    let c = code.trim().to_ascii_uppercase();
    if c.is_empty() { "EUR".into() } else { c }
}

fn add_code(set: &mut std::collections::BTreeSet<String>, code: &str, amount: Dec4) {
    if !amount.is_zero() {
        set.insert(norm_currency(code));
    }
}

/// Value of work minus the cost of people, expenses and other costs per project (old
/// `profitability_by_project`).
pub fn profitability(r: &Reader, f: &ProfitFilters) -> Result<ProfitReport> {
    let default_currency = twb_prices::office_currency(r)?;
    let mut work_value: BTreeMap<Option<i64>, Dec4> = BTreeMap::new();
    let mut labor: BTreeMap<Option<i64>, (Dec4, Dec4)> = BTreeMap::new();
    let mut expenses: BTreeMap<Option<i64>, (Dec4, std::collections::BTreeSet<String>)> =
        BTreeMap::new();
    let mut costs: BTreeMap<Option<i64>, (Dec4, std::collections::BTreeSet<String>)> =
        BTreeMap::new();
    let mut revenue: BTreeMap<Option<i64>, (Dec4, std::collections::BTreeSet<String>)> =
        BTreeMap::new();

    let money_filter = "t.work_date BETWEEN ? AND ?";
    let values = vec![value(&f.start.to_string()), value(&f.end.to_string())];
    for e in money::billable_money(r, money_filter, &values, false)? {
        let acc = work_value.entry(e.project_id).or_insert(Dec4::ZERO);
        *acc = acc.add(e.amount)?;
    }
    for (project_id, fee) in twb_prices::fees::totals_by_project(r, f.start, f.end)? {
        let acc = work_value.entry(Some(project_id)).or_insert(Dec4::ZERO);
        *acc = acc.add(fee)?;
    }
    for e in money::labor_cost(r, money_filter, &values)? {
        let acc = labor
            .entry(e.project_id)
            .or_insert((Dec4::ZERO, Dec4::ZERO));
        acc.0 = acc.0.add(e.amount)?;
        if e.rate.is_none() {
            acc.1 = acc.1.add(e.hours)?;
        }
    }
    {
        let mut q = r.prepare(
            "SELECT project_id, upper(coalesce(nullif(trim(currency_code), ''), 'EUR')),
                    sum(amount + coalesce(tax_amount, 0))
             FROM expenses
             WHERE expense_date BETWEEN ?1 AND ?2 AND status <> 'rejected'
             GROUP BY project_id, upper(coalesce(nullif(trim(currency_code), ''), 'EUR'))",
        )?;
        let rows = q.query_map(params![f.start, f.end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Dec4>(2)?,
            ))
        })?;
        for row in rows {
            let (pid, code, amount) = row?;
            let acc = expenses.entry(pid).or_default();
            acc.0 = acc.0.add(amount)?;
            add_code(&mut acc.1, &code, amount);
        }
    }
    {
        let mut q = r.prepare(
            "SELECT project_id, upper(coalesce(nullif(trim(currency_code), ''), 'EUR')), sum(amount)
             FROM project_costs WHERE cost_date BETWEEN ?1 AND ?2
             GROUP BY project_id, upper(coalesce(nullif(trim(currency_code), ''), 'EUR'))",
        )?;
        let rows = q.query_map(params![f.start, f.end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Dec4>(2)?,
            ))
        })?;
        for row in rows {
            let (pid, code, amount) = row?;
            let acc = costs.entry(pid).or_default();
            acc.0 = acc.0.add(amount)?;
            add_code(&mut acc.1, &code, amount);
        }
    }
    {
        let mut q = r.prepare(
            "SELECT i.project_id, upper(coalesce(nullif(trim(coalesce(p.currency, i.currency_code)), ''), 'EUR')),
                    sum(p.amount)
             FROM payments p JOIN invoices i ON i.id = p.invoice_id
             WHERE p.payment_date BETWEEN ?1 AND ?2 AND p.status = 'completed'
             GROUP BY i.project_id, upper(coalesce(nullif(trim(coalesce(p.currency, i.currency_code)), ''), 'EUR'))",
        )?;
        let rows = q.query_map(params![f.start, f.end], |x| {
            Ok((
                x.get::<_, Option<i64>>(0)?,
                x.get::<_, String>(1)?,
                x.get::<_, Dec4>(2)?,
            ))
        })?;
        for row in rows {
            let (pid, code, amount) = row?;
            let acc = revenue.entry(pid).or_default();
            acc.0 = acc.0.add(amount)?;
            add_code(&mut acc.1, &code, amount);
        }
    }
    let mut ids: std::collections::BTreeSet<Option<i64>> = std::collections::BTreeSet::new();
    ids.extend(work_value.keys().copied());
    ids.extend(labor.keys().copied());
    ids.extend(expenses.keys().copied());
    ids.extend(costs.keys().copied());
    ids.extend(revenue.keys().copied());
    let mut names: HashMap<i64, String> = HashMap::new();
    {
        let mut q = r.prepare("SELECT id, name FROM projects")?;
        let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            names.insert(id, name);
        }
    }
    let mut rows = Vec::new();
    for pid in ids {
        let work = *work_value.get(&pid).unwrap_or(&Dec4::ZERO);
        let (labor_cost, unknown_hours) =
            labor.get(&pid).copied().unwrap_or((Dec4::ZERO, Dec4::ZERO));
        let (exp_total, exp_codes) = expenses.get(&pid).cloned().unwrap_or_default();
        let (cost_total, cost_codes) = costs.get(&pid).cloned().unwrap_or_default();
        let (rev_total, rev_codes) = revenue.get(&pid).cloned().unwrap_or_default();
        let total_cost = labor_cost.add(exp_total)?.add(cost_total)?;
        let profit = work.sub(total_cost)?;
        let mut profit_currencies = std::collections::BTreeSet::new();
        if !work.is_zero() || !labor_cost.is_zero() {
            profit_currencies.insert(default_currency.clone());
        }
        profit_currencies.extend(exp_codes.iter().cloned());
        profit_currencies.extend(cost_codes.iter().cloned());
        let mixed = profit_currencies.len() > 1;
        let single =
            |amount: Dec4, codes: &std::collections::BTreeSet<String>| -> (Option<String>, bool) {
                if codes.len() > 1 {
                    (None, true)
                } else if amount.is_zero() || codes.len() != 1 {
                    (None, false)
                } else {
                    (codes.iter().next().cloned(), false)
                }
            };
        let (rev_currency, rev_mixed) = single(rev_total, &rev_codes);
        let (exp_currency, exp_mixed) = single(exp_total, &exp_codes);
        let (cost_currency, cost_mixed) = single(cost_total, &cost_codes);
        let margin_percent = if mixed {
            None
        } else if work > Dec4::ZERO {
            Some(profit.percent_of(work, 2)?)
        } else {
            Some(Dec4::ZERO)
        };
        let margin_currency = if mixed {
            None
        } else if profit_currencies.len() == 1 {
            profit_currencies.iter().next().cloned()
        } else {
            Some(default_currency.clone())
        };
        let project_name = match pid {
            None => "No project".to_owned(),
            Some(id) => names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| format!("Project {id}")),
        };
        rows.push(ProfitRow {
            project_id: pid,
            project_name,
            revenue: rev_total.round_to(2)?,
            revenue_currency: rev_currency,
            revenue_mixed_currencies: rev_mixed,
            work_value: work.round_to(2)?,
            labor_cost: labor_cost.round_to(2)?,
            expenses: exp_total.round_to(2)?,
            expenses_currency: exp_currency,
            expenses_mixed_currencies: exp_mixed,
            project_costs: cost_total.round_to(2)?,
            project_costs_currency: cost_currency,
            project_costs_mixed_currencies: cost_mixed,
            total_cost: if mixed {
                None
            } else {
                Some(total_cost.round_to(2)?)
            },
            margin: if mixed {
                None
            } else {
                Some(profit.round_to(2)?)
            },
            margin_currency,
            margin_percent,
            mixed_currencies: mixed,
            unknown_cost_hours: unknown_hours.round_to(2)?,
        });
    }
    rows.sort_by(|a, b| match (a.margin, b.margin) {
        (Some(x), Some(y)) => y.raw().cmp(&x.raw()),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.project_name.cmp(&b.project_name),
    });

    // Totals, as the old `_profit_report_data`.
    let (work_value_total, work_currency, work_mixed) =
        profit_column_total(&rows, |r| r.work_value, None, |_| false, &default_currency)?;
    let (revenue_total, revenue_currency, revenue_mixed) = profit_column_total(
        &rows,
        |r| r.revenue,
        Some(|r| r.revenue_currency.as_deref()),
        |r| r.revenue_mixed_currencies,
        &default_currency,
    )?;
    let (labor_total, labor_currency, labor_mixed) =
        profit_column_total(&rows, |r| r.labor_cost, None, |_| false, &default_currency)?;
    let (expenses_total, expenses_currency, expenses_mixed) = profit_column_total(
        &rows,
        |r| r.expenses,
        Some(|r| r.expenses_currency.as_deref()),
        |r| r.expenses_mixed_currencies,
        &default_currency,
    )?;
    let (costs_total, costs_currency, costs_mixed) = profit_column_total(
        &rows,
        |r| r.project_costs,
        Some(|r| r.project_costs_currency.as_deref()),
        |r| r.project_costs_mixed_currencies,
        &default_currency,
    )?;
    let mut profit_currencies = std::collections::BTreeSet::new();
    let mut profit_mixed = rows.iter().any(|r| r.mixed_currencies);
    for row in &rows {
        if !row.work_value.is_zero() || !row.labor_cost.is_zero() {
            profit_currencies.insert(default_currency.clone());
        }
        if row.expenses_mixed_currencies {
            profit_mixed = true;
        } else if !row.expenses.is_zero() {
            match &row.expenses_currency {
                Some(c) => {
                    profit_currencies.insert(c.clone());
                }
                None => profit_mixed = true,
            }
        }
        if row.project_costs_mixed_currencies {
            profit_mixed = true;
        } else if !row.project_costs.is_zero() {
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
    let margin_sum = rows
        .iter()
        .filter_map(|r| r.margin)
        .try_fold(Dec4::ZERO, |a, b| a.add(b))?;
    let (margin_total, margin_currency, margin_percent, total_cost_total) = if profit_mixed {
        (None, None, None, None)
    } else {
        let margin = margin_sum.round_to(2)?;
        let margin_percent = match work_value_total {
            Some(work) if work > Dec4::ZERO => Some(margin.percent_of(work, 2)?),
            _ => Some(Dec4::ZERO),
        };
        let cost = labor_total
            .unwrap_or(Dec4::ZERO)
            .add(expenses_total.unwrap_or(Dec4::ZERO))?
            .add(costs_total.unwrap_or(Dec4::ZERO))?
            .round_to(2)?;
        (
            Some(margin),
            Some(if profit_currencies.len() == 1 {
                profit_currencies
                    .iter()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| default_currency.clone())
            } else {
                default_currency.clone()
            }),
            margin_percent,
            Some(cost),
        )
    };
    let unknown_cost_hours = rows
        .iter()
        .try_fold(Dec4::ZERO, |a, r| a.add(r.unknown_cost_hours))?
        .round_to(2)?;
    let mixed_currency =
        work_mixed || revenue_mixed || labor_mixed || expenses_mixed || costs_mixed || profit_mixed;
    let mut currencies = std::collections::BTreeSet::new();
    if rows
        .iter()
        .any(|r| !r.work_value.is_zero() || !r.labor_cost.is_zero())
    {
        currencies.insert(default_currency.clone());
    }
    for row in &rows {
        if let Some(c) = &row.revenue_currency
            && !row.revenue.is_zero()
        {
            currencies.insert(c.clone());
        }
        if let Some(c) = &row.expenses_currency
            && !row.expenses.is_zero()
        {
            currencies.insert(c.clone());
        }
        if let Some(c) = &row.project_costs_currency
            && !row.project_costs.is_zero()
        {
            currencies.insert(c.clone());
        }
    }
    Ok(ProfitReport {
        rows,
        totals: ProfitTotals {
            work_value: work_value_total,
            revenue: revenue_total,
            labor_cost: labor_total,
            expenses: expenses_total,
            project_costs: costs_total,
            total_cost: total_cost_total,
            margin: margin_total,
            margin_percent,
            unknown_cost_hours,
            work_value_currency: work_currency,
            revenue_currency,
            labor_cost_currency: labor_currency,
            expenses_currency,
            project_costs_currency: costs_currency,
            margin_currency,
        },
        unknown_cost_hours,
        mixed_currency,
        currencies: currencies.into_iter().collect(),
        default_currency,
        start_date: f.start,
        end_date: f.end,
    })
}

type ProfitCurrency = for<'a> fn(&'a ProfitRow) -> Option<&'a str>;

/// One money column of the profit report totals, as the old `column_total`.
fn profit_column_total(
    rows: &[ProfitRow],
    key: fn(&ProfitRow) -> Dec4,
    currency_key: Option<ProfitCurrency>,
    mixed_key: fn(&ProfitRow) -> bool,
    default_currency: &str,
) -> Result<(Option<Dec4>, Option<String>, bool)> {
    let mut total = Dec4::ZERO;
    let mut codes = std::collections::BTreeSet::new();
    let mut mixed = false;
    for row in rows {
        let amount = key(row);
        total = total.add(amount)?;
        if mixed_key(row) {
            mixed = true;
            continue;
        }
        if amount.is_zero() {
            continue;
        }
        let code = match currency_key {
            None => default_currency.to_owned(),
            Some(get) => match get(row) {
                Some(code) if !code.is_empty() => code.to_owned(),
                _ => {
                    mixed = true;
                    continue;
                }
            },
        };
        codes.insert(code);
    }
    if mixed || codes.len() > 1 {
        Ok((None, None, true))
    } else {
        let currency = codes
            .iter()
            .next()
            .cloned()
            .unwrap_or_else(|| default_currency.to_owned());
        Ok((Some(total.round_to(2)?), Some(currency), false))
    }
}
