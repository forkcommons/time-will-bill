//! `tax_rules`, the only table this area writes, and which rate applies to a project or client.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::Value;
use twb_core::{
    Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx,
    User, list,
};

use crate::words;

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaxRule {
    pub id: i64,
    pub name: String,
    pub country: Option<String>,
    pub region: Option<String>,
    pub client_id: Option<i64>,
    pub client_name: Option<String>,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub tax_code: Option<String>,
    pub rate_percent: Dec4,
    pub compound: bool,
    pub inclusive: bool,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// What a rule holds, without the numbers the program gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    pub name: String,
    pub country: Option<String>,
    pub region: Option<String>,
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
    pub tax_code: Option<String>,
    pub rate_percent: Dec4,
    pub compound: bool,
    pub inclusive: bool,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub active: bool,
}

const COLUMNS: &str =
    "t.id, t.name, t.country, t.region, t.client_id, c.name, t.project_id, p.name,
    t.tax_code, t.rate_percent, t.compound, t.inclusive, t.start_date, t.end_date, t.active,
    t.created_at, t.updated_at";
const FROM: &str = "tax_rules t LEFT JOIN clients c ON c.id = t.client_id
    LEFT JOIN projects p ON p.id = t.project_id";

fn read_rule(row: &Row) -> twb_core::rusqlite::Result<TaxRule> {
    Ok(TaxRule {
        id: row.get(0)?,
        name: row.get(1)?,
        country: row.get(2)?,
        region: row.get(3)?,
        client_id: row.get(4)?,
        client_name: row.get(5)?,
        project_id: row.get(6)?,
        project_name: row.get(7)?,
        tax_code: row.get(8)?,
        rate_percent: row.get(9)?,
        compound: row.get(10)?,
        inclusive: row.get(11)?,
        start_date: row.get(12)?,
        end_date: row.get(13)?,
        active: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
    })
}

fn missing() -> Error {
    Error::not_found("Tax rule not found")
}

pub fn get(r: &Reader, id: i64) -> Result<TaxRule> {
    r.query_row(
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE t.id = ?1"),
        [id],
        read_rule,
    )
    .optional()?
    .ok_or_else(missing)
}

/// Newest first.
pub fn page(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<TaxRule>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: FROM,
        sort: &[
            ("created_at", "t.created_at"),
            ("name", "t.name"),
            ("rate_percent", "t.rate_percent"),
        ],
        default_sort: "-created_at",
        search: &["t.name", "t.tax_code", "c.name", "p.name"],
        ..ListSpec::DEFAULT
    };
    list(r, user, &SPEC, query, Filter::new(), read_rule)
}

fn check_link(r: &Reader, table: &'static str, field: &str, id: Option<i64>) -> Result<()> {
    let Some(id) = id else { return Ok(()) };
    let found: bool = r.query_row(
        &format!("SELECT count(*) > 0 FROM {table} WHERE id = ?1"),
        [id],
        |x| x.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::field(field, "This entry does not exist."))
    }
}

fn check(r: &Reader, v: &Values) -> Result<()> {
    if v.name.trim().is_empty() {
        return Err(Error::field("name", "Missing required fields: name"));
    }
    if let (Some(start), Some(end)) = (v.start_date, v.end_date)
        && end < start
    {
        return Err(Error::field(
            "end_date",
            "The end date is before the start date.",
        ));
    }
    check_link(r, "clients", "client_id", v.client_id)?;
    check_link(r, "projects", "project_id", v.project_id)
}

pub fn create(tx: &Tx, v: Values) -> Result<TaxRule> {
    check(tx, &v)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO tax_rules (name, country, region, client_id, project_id, tax_code, rate_percent,
             compound, inclusive, start_date, end_date, active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![
            v.name.trim(),
            v.country,
            v.region,
            v.client_id,
            v.project_id,
            v.tax_code,
            v.rate_percent,
            v.compound,
            v.inclusive,
            v.start_date,
            v.end_date,
            v.active,
            now
        ],
    )?;
    let rule = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("tax_rule", rule.id, &rule.name).after(&rule))?;
    Ok(rule)
}

pub fn values_of(rule: &TaxRule) -> Values {
    Values {
        name: rule.name.clone(),
        country: rule.country.clone(),
        region: rule.region.clone(),
        client_id: rule.client_id,
        project_id: rule.project_id,
        tax_code: rule.tax_code.clone(),
        rate_percent: rule.rate_percent,
        compound: rule.compound,
        inclusive: rule.inclusive,
        start_date: rule.start_date,
        end_date: rule.end_date,
        active: rule.active,
    }
}

pub fn update(tx: &Tx, id: i64, change: impl FnOnce(&mut Values) -> Result<()>) -> Result<TaxRule> {
    let old = get(tx, id)?;
    let mut v = values_of(&old);
    change(&mut v)?;
    check(tx, &v)?;
    tx.execute(
        "UPDATE tax_rules SET name = ?1, country = ?2, region = ?3, client_id = ?4, project_id = ?5,
             tax_code = ?6, rate_percent = ?7, compound = ?8, inclusive = ?9, start_date = ?10,
             end_date = ?11, active = ?12, updated_at = ?13 WHERE id = ?14",
        params![
            v.name.trim(),
            v.country,
            v.region,
            v.client_id,
            v.project_id,
            v.tax_code,
            v.rate_percent,
            v.compound,
            v.inclusive,
            v.start_date,
            v.end_date,
            v.active,
            tx.now(),
            id
        ],
    )?;
    let rule = get(tx, id)?;
    tx.log(
        Change::updated("tax_rule", id, &rule.name)
            .before(&old)
            .after(&rule),
    )?;
    Ok(rule)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute("DELETE FROM tax_rules WHERE id = ?1", [id])?;
    tx.log(Change::deleted("tax_rule", id, &old.name).before(&old))?;
    Ok(())
}

/// The rate a tax rule gives on a day: a rule of the project, else one of the client; of several the
/// highest. `None`: no rule applies. The old program puts this rate on a bill at every recalculation.
/// Country, region, compound and inclusive of a rule are stored and not used, as before.
pub fn rule_rate(
    r: &Reader,
    project_id: Option<i64>,
    client_id: Option<i64>,
    on: Date,
) -> Result<Option<Dec4>> {
    for (column, id) in [("project_id", project_id), ("client_id", client_id)] {
        let Some(id) = id else { continue };
        let rate: Option<Dec4> = r.query_row(
            &format!(
                "SELECT max(rate_percent) FROM tax_rules WHERE active = 1 AND {column} = ?1
                 AND (start_date IS NULL OR start_date <= ?2) AND (end_date IS NULL OR end_date >= ?2)"
            ),
            params![id, on],
            |x| x.get(0),
        )?;
        if rate.is_some() {
            return Ok(rate);
        }
    }
    Ok(None)
}

/// A rate kept in the custom fields of a project or client.
fn custom_rate(r: &Reader, table: &'static str, id: i64, keys: &[&str]) -> Result<Option<Dec4>> {
    let text: Option<Option<String>> = r
        .query_row(
            &format!("SELECT custom_fields FROM {table} WHERE id = ?1"),
            [id],
            |x| x.get(0),
        )
        .optional()?;
    let Some(fields) = text
        .flatten()
        .and_then(|t| twb_core::serde_json::from_str::<Value>(&t).ok())
    else {
        return Ok(None);
    };
    Ok(keys
        .iter()
        .find_map(|key| words::parse_rate_value(fields.get(key)?).ok()))
}

/// The rate a new bill made from hours starts with: a tax rule, else the project's field
/// `tax_rate`, else the client's `default_tax_rate` or `tax_rate`, else 0.
pub fn default_rate(r: &Reader, project_id: Option<i64>, on: Date) -> Result<Dec4> {
    let client_id: Option<i64> = match project_id {
        Some(id) => r
            .query_row("SELECT client_id FROM projects WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?
            .flatten(),
        None => None,
    };
    if let Some(rate) = rule_rate(r, project_id, client_id, on)? {
        return Ok(rate);
    }
    if let Some(id) = project_id
        && let Some(rate) = custom_rate(r, "projects", id, &["tax_rate"])?
    {
        return Ok(rate);
    }
    if let Some(id) = client_id
        && let Some(rate) = custom_rate(r, "clients", id, &["default_tax_rate", "tax_rate"])?
    {
        return Ok(rate);
    }
    Ok(Dec4::ZERO)
}

/// A name to choose from in the form of a rule.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Choice {
    pub id: i64,
    pub name: String,
}

pub fn choices(r: &Reader, table: &'static str) -> Result<Vec<Choice>> {
    let mut q = r.prepare(&format!(
        "SELECT id, name FROM {table} ORDER BY name COLLATE NOCASE, id"
    ))?;
    let rows = q.query_map([], |x| {
        Ok(Choice {
            id: x.get(0)?,
            name: x.get(1)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
