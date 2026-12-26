//! Reading and writing `projects` and `project_members`, the tables of this area.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{Connection, OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx,
    User, list,
};

use crate::rules::{self, BillingType, Status};

const COLUMNS: &str = "p.id, p.name, p.client_id, p.quote_id, p.description, p.billable, p.is_fixed_fee,
    p.hourly_rate, p.billing_ref, p.code, p.status, p.estimated_hours, p.budget_amount,
    p.budget_threshold_percent, p.custom_fields, p.created_at, p.updated_at, p.last_used_at,
    p.archived_at, p.archived_by, p.archived_reason, p.color, p.created_by, coalesce(c.name, 'Unknown Client')";

const FROM: &str = "projects p LEFT JOIN clients c ON c.id = p.client_id";

#[derive(Debug, Clone)]
pub struct RawProject {
    pub id: i64,
    pub name: String,
    pub client_id: i64,
    pub quote_id: Option<i64>,
    pub description: Option<String>,
    pub billable: bool,
    pub is_fixed_fee: bool,
    pub hourly_rate: Option<Dec4>,
    pub billing_ref: Option<String>,
    pub code: Option<String>,
    pub status: Status,
    pub estimated_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub budget_threshold_percent: i64,
    pub custom_fields: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_used_at: Option<Instant>,
    pub archived_at: Option<Instant>,
    pub archived_by: Option<i64>,
    pub archived_reason: Option<String>,
    pub color: Option<String>,
    pub created_by: Option<i64>,
    pub client_name: String,
}

impl RawProject {
    pub fn billing_type(&self) -> BillingType {
        BillingType::from_flags(self.billable, self.is_fixed_fee)
    }
}

/// A project as the API and the screens show it (old Project.to_dict).
#[derive(Debug, Clone, Serialize, TS)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub code: Option<String>,
    pub code_display: String,
    pub client_id: i64,
    pub client: String,
    pub quote_id: Option<i64>,
    pub description: Option<String>,
    pub billable: bool,
    pub is_fixed_fee: bool,
    pub billing_type: BillingType,
    pub hourly_rate: Option<Dec4>,
    pub billing_ref: Option<String>,
    pub status: Status,
    pub estimated_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub budget_threshold_percent: i64,
    #[ts(type = "Record<string, unknown>")]
    pub custom_fields: Value,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_used_at: Option<Instant>,
    pub archived_at: Option<Instant>,
    pub archived_by: Option<i64>,
    pub archived_reason: Option<String>,
    pub color: Option<String>,
    pub is_archived: bool,
    pub total_hours: Dec4,
    pub total_billable_hours: Dec4,
    pub estimated_cost: Option<Dec4>,
    pub budget_consumed_amount: Dec4,
    pub budget_threshold_exceeded: bool,
    pub total_costs: Dec4,
    pub total_billable_costs: Dec4,
    pub total_project_value: Dec4,
    pub is_favorite: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_archive: bool,
}

pub fn read_raw(row: &Row) -> twb_core::rusqlite::Result<RawProject> {
    Ok(RawProject {
        id: row.get(0)?,
        name: row.get(1)?,
        client_id: row.get(2)?,
        quote_id: row.get(3)?,
        description: row.get(4)?,
        billable: row.get(5)?,
        is_fixed_fee: row.get(6)?,
        hourly_rate: row.get(7)?,
        billing_ref: row.get(8)?,
        code: row.get(9)?,
        status: row.get(10)?,
        estimated_hours: row.get(11)?,
        budget_amount: row.get(12)?,
        budget_threshold_percent: row.get(13)?,
        custom_fields: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        last_used_at: row.get(17)?,
        archived_at: row.get(18)?,
        archived_by: row.get(19)?,
        archived_reason: row.get(20)?,
        color: row.get(21)?,
        created_by: row.get(22)?,
        client_name: row.get(23)?,
    })
}

pub fn raw_by_id(c: &Connection, id: i64) -> Result<Option<RawProject>> {
    Ok(c.query_row(
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE p.id = ?1"),
        [id],
        read_raw,
    )
    .optional()?)
}

/// The project, if this person may see it. Else "not found".
pub fn visible(c: &Connection, user: &User, id: i64) -> Result<RawProject> {
    let scope = user.scope(c)?;
    let Some(raw) = raw_by_id(c, id)? else {
        return Err(Error::not_found("Project not found"));
    };
    if !scope.allows_project(id) {
        return Err(Error::not_found("Project not found"));
    }
    Ok(raw)
}

pub fn can_edit(user: &User, created_by: Option<i64>) -> bool {
    user.is_admin
        || user.can_any(&["edit_projects", "edit_all_projects"])
        || (user.can("edit_own_projects") && created_by == Some(user.id))
}

/// As the old API: an owner may also change their project with a write token.
pub fn can_edit_api(user: &User, created_by: Option<i64>) -> bool {
    can_edit(user, created_by) || created_by == Some(user.id)
}

pub fn can_delete(user: &User, created_by: Option<i64>) -> bool {
    user.is_admin
        || user.can_any(&["delete_projects", "delete_all_projects"])
        || (user.can("delete_own_projects") && created_by == Some(user.id))
}

pub fn can_archive(user: &User) -> bool {
    user.is_admin || user.can("archive_projects")
}

fn parse_custom_fields(text: &Option<String>) -> Value {
    text.as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

pub fn code_display(code: &Option<String>, name: &str) -> String {
    match code {
        Some(code) if !code.is_empty() => code.clone(),
        _ => name
            .replace(' ', "")
            .to_uppercase()
            .chars()
            .take(4)
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Rates and totals
// ---------------------------------------------------------------------------

pub struct EntryRate {
    pub id: i64,
    pub user_id: i64,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: Date,
    pub duration_seconds: i64,
    pub billable_rate: Option<Dec4>,
    pub billable: bool,
    pub paid: bool,
}

fn entry_rows(r: &Reader, project_id: i64, budget: bool) -> Result<Vec<EntryRate>> {
    let mut sql = String::from(
        "SELECT t.id, t.user_id, t.client_id, t.task_id, t.work_date, coalesce(t.duration_seconds, 0),
                t.billable_rate, t.billable, t.paid
         FROM time_entries t
         WHERE t.project_id = ?1 AND t.end_time IS NOT NULL AND t.billable = 1",
    );
    if !budget {
        // A fixed fee project bills its hours through its fees, unless an invoice line holds them.
        sql.push_str(
            " AND (?2 = 0 OR EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
               WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.status <> 'cancelled'))",
        );
    }
    let raw = raw_by_id(r, project_id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    let fixed = i64::from(raw.is_fixed_fee);
    let map = |x: &Row| {
        Ok(EntryRate {
            id: x.get(0)?,
            user_id: x.get(1)?,
            client_id: x.get(2)?,
            task_id: x.get(3)?,
            work_date: x.get(4)?,
            duration_seconds: x.get(5)?,
            billable_rate: x.get(6)?,
            billable: x.get(7)?,
            paid: x.get(8)?,
        })
    };
    let mut q = r.prepare(&sql)?;
    let rows = if budget {
        q.query_map(params![project_id], map)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        q.query_map(params![project_id, fixed], map)?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    Ok(rows)
}

fn override_rate(
    r: &Reader,
    project_id: i64,
    user_id: Option<i64>,
    day: Date,
) -> Result<Option<Dec4>> {
    Ok(r.query_row(
        "SELECT hourly_rate FROM rate_overrides
         WHERE project_id = ?1 AND user_id IS ?2
           AND (effective_from IS NULL OR effective_from <= ?3)
           AND (effective_to IS NULL OR effective_to >= ?3)
         ORDER BY (effective_from IS NULL) ASC, effective_from DESC, id DESC LIMIT 1",
        params![project_id, user_id, day],
        |x| x.get(0),
    )
    .optional()?)
}

/// The configured rate for an entry: person override, task price, project override, project, client.
/// `twb_prices::price_for` answers this once the prices area is built.
fn configured_rate(r: &Reader, raw: &RawProject, e: &EntryRate) -> Result<(Dec4, bool)> {
    let query = twb_prices::PriceQuery {
        user_id: e.user_id,
        project_id: Some(raw.id),
        client_id: e.client_id.or(Some(raw.client_id)),
        task_id: e.task_id,
        work_date: e.work_date,
    };
    if let Ok(price) = twb_prices::price_for(r, &query) {
        return Ok(match price.rate {
            Some(rate) => (rate, true),
            None => (Dec4::ZERO, false),
        });
    }
    // The prices area is not built yet: the same order of rules, from the tables.
    if let Some(rate) = override_rate(r, raw.id, Some(e.user_id), e.work_date)? {
        return Ok((rate, true));
    }
    if let Some(task_id) = e.task_id
        && let Some((project_id, rate)) = r
            .query_row(
                "SELECT project_id, hourly_rate FROM tasks WHERE id = ?1",
                [task_id],
                |x| Ok((x.get::<_, i64>(0)?, x.get::<_, Option<Dec4>>(1)?)),
            )
            .optional()?
        && project_id == raw.id
        && let Some(rate) = rate
    {
        return Ok((rate, true));
    }
    if let Some(rate) = override_rate(r, raw.id, None, e.work_date)? {
        return Ok((rate, true));
    }
    if let Some(rate) = raw.hourly_rate
        && !rate.is_zero()
    {
        return Ok((rate, true));
    }
    let default_rate: Option<Dec4> = r
        .query_row(
            "SELECT default_hourly_rate FROM clients WHERE id = ?1",
            [raw.client_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    if let Some(rate) = default_rate
        && !rate.is_zero()
    {
        return Ok((rate, true));
    }
    Ok((Dec4::ZERO, false))
}

pub fn hours_of(seconds: i64) -> Result<Dec4> {
    if seconds <= 0 {
        return Ok(Dec4::ZERO);
    }
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// Billable money of a project, as old billable_money. `budget` values fixed fee hours too.
pub fn billable_money(r: &Reader, raw: &RawProject, budget: bool) -> Result<Dec4> {
    let mut total = Dec4::ZERO;
    for e in entry_rows(r, raw.id, budget)? {
        let (rate, _) = match e.billable_rate {
            Some(rate) => (rate.round_to(2)?, true),
            None => configured_rate(r, raw, &e)?,
        };
        let hours = if e.billable {
            hours_of(e.duration_seconds)?
        } else {
            Dec4::ZERO
        };
        total = total.add(hours.mul(rate)?)?;
    }
    Ok(total)
}

fn costs_total(r: &Reader, project_id: i64) -> Result<(Dec4, Dec4)> {
    let (all, billable): (Dec4, Dec4) = r.query_row(
        "SELECT coalesce(sum(amount), 0), coalesce(sum(CASE WHEN billable = 1 THEN amount ELSE 0 END), 0)
         FROM project_costs WHERE project_id = ?1",
        [project_id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    Ok((all, billable))
}

fn fees_total(r: &Reader, project_id: i64) -> Result<Dec4> {
    Ok(r.query_row(
        "SELECT coalesce(sum(amount), 0) FROM project_fees WHERE project_id = ?1",
        [project_id],
        |x| x.get(0),
    )?)
}

fn is_favorite(r: &Reader, user_id: i64, project_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM user_favorite_projects WHERE user_id = ?1 AND project_id = ?2)",
        params![user_id, project_id],
        |x| x.get::<_, i64>(0),
    )? != 0)
}

/// The project filled with the numbers that follow from its time, costs and fees.
pub fn project_view(r: &Reader, raw: RawProject, viewer: &User) -> Result<Project> {
    let (total_seconds, billable_seconds): (i64, i64) = r.query_row(
        "SELECT coalesce(sum(coalesce(duration_seconds, 0)), 0),
                coalesce(sum(CASE WHEN billable = 1 THEN coalesce(duration_seconds, 0) ELSE 0 END), 0)
         FROM time_entries WHERE project_id = ?1 AND end_time IS NOT NULL",
        [raw.id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let total_hours = hours_of(total_seconds)?;
    let total_billable_hours = hours_of(billable_seconds)?;
    let budget_consumed_amount = billable_money(r, &raw, true)?;
    let estimated_cost_value = if !raw.billable {
        Dec4::ZERO
    } else if raw.is_fixed_fee {
        billable_money(r, &raw, false)?
    } else {
        budget_consumed_amount
    };
    let estimated_cost = if estimated_cost_value.is_zero() {
        None
    } else {
        Some(estimated_cost_value)
    };
    let (total_costs, total_billable_costs) = costs_total(r, raw.id)?;
    let fees = if raw.is_fixed_fee {
        fees_total(r, raw.id)?
    } else {
        Dec4::ZERO
    };
    let mut total_project_value = estimated_cost_value.add(total_billable_costs)?;
    if raw.is_fixed_fee {
        total_project_value = total_project_value.add(fees)?;
    }
    let budget_threshold_exceeded = match raw.budget_amount {
        Some(budget) if !budget.is_zero() => {
            let threshold = budget.percent(Dec4::from_int(raw.budget_threshold_percent)?, 4)?;
            budget_consumed_amount >= threshold
        }
        _ => false,
    };
    Ok(Project {
        id: raw.id,
        name: raw.name.clone(),
        code: raw.code.clone(),
        code_display: code_display(&raw.code, &raw.name),
        client_id: raw.client_id,
        client: raw.client_name.clone(),
        quote_id: raw.quote_id,
        description: raw.description.clone(),
        billable: raw.billable,
        is_fixed_fee: raw.is_fixed_fee,
        billing_type: raw.billing_type(),
        hourly_rate: raw.hourly_rate,
        billing_ref: raw.billing_ref.clone(),
        status: raw.status,
        estimated_hours: raw.estimated_hours,
        budget_amount: raw.budget_amount,
        budget_threshold_percent: raw.budget_threshold_percent,
        custom_fields: parse_custom_fields(&raw.custom_fields),
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        last_used_at: raw.last_used_at,
        archived_at: raw.archived_at,
        archived_by: raw.archived_by,
        archived_reason: raw.archived_reason.clone(),
        color: raw.color.clone(),
        is_archived: raw.status == Status::Archived,
        total_hours,
        total_billable_hours,
        estimated_cost,
        budget_consumed_amount,
        budget_threshold_exceeded,
        total_costs,
        total_billable_costs,
        total_project_value,
        is_favorite: is_favorite(r, viewer.id, raw.id)?,
        can_edit: can_edit_api(viewer, raw.created_by),
        can_delete: can_delete(viewer, raw.created_by),
        can_archive: can_archive(viewer),
    })
}

pub fn get(r: &Reader, user: &User, id: i64) -> Result<Project> {
    let raw = visible(r, user, id)?;
    project_view(r, raw, user)
}

// ---------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
pub struct Filters {
    /// None or "all": every status.
    pub status: Option<String>,
    pub client_id: Option<i64>,
    pub client: Option<String>,
    pub favorites: bool,
    pub billing_type: Option<BillingType>,
    /// (key, value) from `custom_field_<key>`.
    pub custom_fields: Vec<(String, String)>,
}

const SPEC: ListSpec = ListSpec {
    select: COLUMNS,
    from: FROM,
    sort: &[
        ("name", "p.name"),
        ("code", "p.code"),
        ("client", "c.name"),
        ("status", "p.status"),
        ("estimated_hours", "p.estimated_hours"),
        ("created_at", "p.created_at"),
        ("updated_at", "p.updated_at"),
        ("last_used_at", "p.last_used_at"),
    ],
    price_sort: &[
        ("hourly_rate", "p.hourly_rate"),
        ("budget_amount", "p.budget_amount"),
    ],
    cost_sort: &[],
    default_sort: "-last_used_at",
    search: &["p.name", "p.description"],
};

/// One page of projects this person may see.
pub fn page(
    r: &Reader,
    user: &User,
    filters: &Filters,
    query: &ListQuery,
) -> Result<Page<Project>> {
    let scope = user.scope(r)?;
    let mut filter = Filter::new();
    filter.and(scope.projects("p.id"));
    if let Some(status) = filters
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
    {
        let status = Status::parse(status)?;
        filter.bind("p.status = ?", status.as_str().to_owned());
    }
    if let Some(client_id) = filters.client_id {
        filter.bind("p.client_id = ?", client_id);
    }
    if let Some(client) = filters
        .client
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        filter.bind("c.name = ?", client.to_owned());
    }
    if filters.favorites {
        filter.bind(
            "EXISTS (SELECT 1 FROM user_favorite_projects fav WHERE fav.project_id = p.id AND fav.user_id = ?)",
            user.id,
        );
    }
    if let Some(kind) = filters.billing_type {
        match kind {
            BillingType::Hourly => {
                filter.and("(p.billable = 1 AND p.is_fixed_fee = 0)");
            }
            BillingType::Fixed => {
                filter.and("(p.billable = 1 AND p.is_fixed_fee = 1)");
            }
            BillingType::Nonbillable => {
                filter.and("(p.billable = 0)");
            }
        }
    }
    for (key, value) in &filters.custom_fields {
        // The key must be a defined project field with a safe shape; it is compared in the SQL text
        // as one bound pair, never put in as SQL.
        let known: i64 = r.query_row(
            "SELECT count(*) FROM custom_field_definitions WHERE entity_type = 'project' AND field_key = ?1",
            [key],
            |x| x.get(0),
        )?;
        if known == 0 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        filter.bind(
            "EXISTS (SELECT 1 FROM json_each(coalesce(p.custom_fields, '{}')) j
               WHERE j.key || '=' || CAST(j.value AS TEXT) = ?)",
            format!("{key}={value}"),
        );
    }
    let raw_page = list(r, user, &SPEC, query, filter, read_raw)?;
    let mut items = Vec::with_capacity(raw_page.items.len());
    for raw in raw_page.items {
        items.push(project_view(r, raw, user)?);
    }
    Ok(Page {
        items,
        total: raw_page.total,
        page: raw_page.page,
        per_page: raw_page.per_page,
    })
}

// ---------------------------------------------------------------------------
// Create, update, status, delete
// ---------------------------------------------------------------------------

pub struct NewProject {
    pub name: String,
    pub client_id: Option<i64>,
    pub quote_id: Option<i64>,
    pub description: Option<String>,
    pub billing_type: Option<BillingType>,
    pub billable: Option<bool>,
    pub is_fixed_fee: Option<bool>,
    pub hourly_rate: Option<Dec4>,
    pub billing_ref: Option<String>,
    pub code: Option<String>,
    pub status: Option<Status>,
    pub estimated_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
    pub budget_threshold_percent: Option<i64>,
    pub color: Option<String>,
    pub custom_fields: Option<Value>,
}

fn client_billable(c: &Connection, client_id: i64) -> Result<bool> {
    let found: Option<i64> = c
        .query_row(
            "SELECT billable FROM clients WHERE id = ?1",
            [client_id],
            |x| x.get(0),
        )
        .optional()?;
    match found {
        Some(v) => Ok(v != 0),
        None => Err(Error::field("client_id", "Invalid client")),
    }
}

fn wanted_type(
    billing_type: Option<BillingType>,
    billable: Option<bool>,
    is_fixed_fee: Option<bool>,
    old: BillingType,
) -> BillingType {
    match billing_type {
        Some(t) => t,
        None => {
            if billable.is_some() || is_fixed_fee.is_some() {
                let (old_billable, old_fixed) = old.flags();
                BillingType::from_flags(
                    billable.unwrap_or(old_billable),
                    is_fixed_fee.unwrap_or(old_fixed),
                )
            } else {
                old
            }
        }
    }
}

fn check_mandatory_fields(c: &Connection, fields: &Option<String>) -> Result<()> {
    let custom: Value = fields
        .as_deref()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_else(|| json!({}));
    let mut q = c.prepare(
        "SELECT field_key, label FROM custom_field_definitions
         WHERE entity_type = 'project' AND is_active = 1 AND is_mandatory = 1 ORDER BY \"order\", id",
    )?;
    let defs = q
        .query_map([], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?)))?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    for (key, label) in defs {
        let present = custom.get(&key).is_some_and(|v| match v {
            Value::Null => false,
            Value::String(s) => !s.trim().is_empty(),
            _ => true,
        });
        if !present {
            return Err(Error::field(
                format!("custom_field_{key}"),
                format!("Custom field '{label}' is required"),
            ));
        }
    }
    Ok(())
}

fn custom_fields_text(value: Option<Value>) -> Option<String> {
    match value {
        Some(Value::Object(map)) if !map.is_empty() => Some(Value::Object(map).to_string()),
        _ => None,
    }
}

fn duplicate_name_check(
    c: &Connection,
    client_id: i64,
    name: &str,
    except: Option<i64>,
) -> Result<()> {
    let found: Option<i64> = c
        .query_row(
            "SELECT id FROM projects WHERE client_id = ?1 AND name = ?2 AND (?3 IS NULL OR id <> ?3) LIMIT 1",
            params![client_id, name, except],
            |x| x.get(0),
        )
        .optional()?;
    if found.is_some() {
        return Err(Error::field(
            "name",
            "A project with this name already exists for this client",
        ));
    }
    Ok(())
}

fn code_in_use(c: &Connection, code: &str, except: Option<i64>) -> Result<bool> {
    let found: Option<i64> = c
        .query_row(
            "SELECT id FROM projects WHERE code = ?1 AND (?2 IS NULL OR id <> ?2) LIMIT 1",
            params![code, except],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub fn create(tx: &Tx, user: &User, new: NewProject) -> Result<Project> {
    let name = rules::clean_name(&new.name)?;
    let client_id = new
        .client_id
        .ok_or_else(|| Error::field("client_id", "Client is required"))?;
    let allows_billing = client_billable(tx, client_id)?;
    duplicate_name_check(tx, client_id, &name, None)?;
    let code = rules::clean_code(new.code)?;
    if let Some(code) = &code
        && code_in_use(tx, code, None)?
    {
        return Err(Error::field("code", "Project code already in use"));
    }
    let billing_type = wanted_type(
        new.billing_type,
        new.billable,
        new.is_fixed_fee,
        BillingType::Hourly,
    );
    let billing_type = if allows_billing {
        billing_type
    } else {
        BillingType::Nonbillable
    };
    let (billable, is_fixed_fee) = billing_type.flags();
    let hourly_rate = match new.hourly_rate {
        Some(rate) => Some(rules::money_non_negative(
            rate,
            "hourly_rate",
            "Hourly rate",
        )?),
        None => None,
    };
    let budget_amount = match new.budget_amount {
        Some(amount) => Some(rules::money_non_negative(
            amount,
            "budget_amount",
            "Budget amount",
        )?),
        None => None,
    };
    let estimated_hours = match new.estimated_hours {
        Some(hours) if hours.is_negative() => {
            return Err(Error::field(
                "estimated_hours",
                "Estimated hours cannot be negative.",
            ));
        }
        Some(hours) => Some(hours.round_to(2)?),
        None => None,
    };
    let threshold = rules::threshold_percent(new.budget_threshold_percent.unwrap_or(80), 80)?;
    let description = rules::clean_description(new.description);
    let billing_ref = rules::clean_billing_ref(new.billing_ref)?;
    let color = rules::clean_color(new.color)?;
    let status = new.status.unwrap_or(Status::Active);
    let fields_text = custom_fields_text(new.custom_fields);
    check_mandatory_fields(tx, &fields_text)?;
    let now = tx.now();
    let (archived_at, archived_by) = if status == Status::Archived {
        (Some(now), Some(user.id))
    } else {
        (None, None)
    };
    tx.execute(
        "INSERT INTO projects (name, client_id, quote_id, description, billable, is_fixed_fee, hourly_rate,
             billing_ref, code, status, estimated_hours, budget_amount, budget_threshold_percent,
             custom_fields, created_at, updated_at, archived_at, archived_by, created_by, color)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15, ?16, ?17, ?18, ?19)",
        params![
            name,
            client_id,
            new.quote_id,
            description,
            billable,
            is_fixed_fee,
            hourly_rate,
            billing_ref,
            code,
            status,
            estimated_hours,
            budget_amount,
            threshold,
            fields_text,
            now,
            archived_at,
            archived_by,
            user.id,
            color,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let raw = raw_by_id(tx, id)?.ok_or_else(|| Error::internal("project was not saved"))?;
    let project = project_view(tx, raw, user)?;
    tx.log(Change::created("project", id, &project.name).after(&project))?;
    tx.event_for(
        "project.created",
        json!({"id": id, "project_id": id, "client_id": client_id}),
        &Audience::new().project(id),
    )?;
    Ok(project)
}

#[derive(Default)]
pub struct Edit {
    pub name: Option<String>,
    pub client_id: Option<i64>,
    pub description: Option<Option<String>>,
    pub billing_type: Option<BillingType>,
    pub billable: Option<bool>,
    pub is_fixed_fee: Option<bool>,
    pub status: Option<Status>,
    pub hourly_rate: Option<Option<Dec4>>,
    pub billing_ref: Option<Option<String>>,
    pub code: Option<Option<String>>,
    pub estimated_hours: Option<Option<Dec4>>,
    pub budget_amount: Option<Option<Dec4>>,
    pub budget_threshold_percent: Option<i64>,
    pub color: Option<Option<String>>,
    pub custom_fields: Option<Option<Value>>,
    pub quote_id: Option<Option<i64>>,
    pub archive_reason: Option<String>,
}

fn has_billed_fee(c: &Connection, project_id: i64) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_fees WHERE project_id = ?1 AND invoice_item_id IS NOT NULL)",
        [project_id],
        |x| x.get::<_, i64>(0),
    )? != 0)
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: Edit) -> Result<Project> {
    let old_raw = visible(tx, user, id)?;
    if !can_edit_api(user, old_raw.created_by) {
        return Err(Error::forbidden());
    }
    let old_project = project_view(tx, old_raw.clone(), user)?;

    let name_changed = edit.name.is_some();
    let name = match edit.name {
        Some(name) => rules::clean_name(&name)?,
        None => old_raw.name.clone(),
    };
    let client_id = edit.client_id.unwrap_or(old_raw.client_id);
    let allows_billing = client_billable(tx, client_id)?;
    if client_id != old_raw.client_id || name_changed {
        duplicate_name_check(tx, client_id, &name, Some(id))?;
    }
    let mut billing_type = wanted_type(
        edit.billing_type,
        edit.billable,
        edit.is_fixed_fee,
        old_raw.billing_type(),
    );
    if !allows_billing {
        billing_type = BillingType::Nonbillable;
    }
    let (billable, is_fixed_fee) = billing_type.flags();
    if old_raw.is_fixed_fee && !is_fixed_fee && has_billed_fee(tx, id)? {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "has_billed_fees",
            "This project has a fee on a bill. Take the fee off its bill before billing the project hourly.",
        ));
    }
    let hourly_rate = match edit.hourly_rate {
        Some(Some(rate)) => Some(rules::money_non_negative(
            rate,
            "hourly_rate",
            "Hourly rate",
        )?),
        Some(None) => None,
        None => old_raw.hourly_rate,
    };
    let budget_amount = match edit.budget_amount {
        Some(Some(amount)) => Some(rules::money_non_negative(
            amount,
            "budget_amount",
            "Budget amount",
        )?),
        Some(None) => None,
        None => old_raw.budget_amount,
    };
    let estimated_hours = match edit.estimated_hours {
        Some(Some(hours)) if hours.is_negative() => {
            return Err(Error::field(
                "estimated_hours",
                "Estimated hours cannot be negative.",
            ));
        }
        Some(Some(hours)) => Some(hours.round_to(2)?),
        Some(None) => None,
        None => old_raw.estimated_hours,
    };
    let budget_threshold_percent = match edit.budget_threshold_percent {
        Some(v) => rules::threshold_percent(v, 0)?,
        None => old_raw.budget_threshold_percent,
    };
    let code = match edit.code {
        Some(None) => None,
        Some(Some(text)) => {
            let clean = rules::clean_code(Some(text))?;
            if let Some(code) = &clean
                && code_in_use(tx, code, Some(id))?
            {
                return Err(Error::field("code", "Project code already in use"));
            }
            clean
        }
        None => old_raw.code.clone(),
    };
    let description = match edit.description {
        Some(value) => rules::clean_description(value),
        None => old_raw.description.clone(),
    };
    let billing_ref = match edit.billing_ref {
        Some(value) => rules::clean_billing_ref(value)?,
        None => old_raw.billing_ref.clone(),
    };
    let color = match edit.color {
        Some(value) => rules::clean_color(value)?,
        None => old_raw.color.clone(),
    };
    let custom_fields = match edit.custom_fields {
        Some(Some(value)) => custom_fields_text(Some(value)),
        Some(None) => None,
        None => old_raw.custom_fields.clone(),
    };
    let quote_id = match edit.quote_id {
        Some(value) => value,
        None => old_raw.quote_id,
    };
    check_mandatory_fields(tx, &custom_fields)?;
    let now = tx.now();
    let status = edit.status.unwrap_or(old_raw.status);
    let (archived_at, archived_by, archived_reason) = if status == Status::Archived {
        if old_raw.status == Status::Archived {
            (
                old_raw.archived_at,
                old_raw.archived_by,
                old_raw.archived_reason.clone(),
            )
        } else {
            (
                Some(now),
                Some(user.id),
                rules::clean_text(edit.archive_reason),
            )
        }
    } else {
        (None, None, None)
    };
    tx.execute(
        "UPDATE projects SET name = ?1, client_id = ?2, quote_id = ?3, description = ?4, billable = ?5,
             is_fixed_fee = ?6, hourly_rate = ?7, billing_ref = ?8, code = ?9, status = ?10,
             estimated_hours = ?11, budget_amount = ?12, budget_threshold_percent = ?13, custom_fields = ?14,
             updated_at = ?15, archived_at = ?16, archived_by = ?17, archived_reason = ?18, color = ?19
         WHERE id = ?20",
        params![
            name,
            client_id,
            quote_id,
            description,
            billable,
            is_fixed_fee,
            hourly_rate,
            billing_ref,
            code,
            status,
            estimated_hours,
            budget_amount,
            budget_threshold_percent,
            custom_fields,
            now,
            archived_at,
            archived_by,
            archived_reason,
            color,
            id,
        ],
    )?;
    let raw = raw_by_id(tx, id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    let project = project_view(tx, raw, user)?;
    tx.log(
        Change::updated("project", id, &project.name)
            .before(&old_project)
            .after(&project),
    )?;
    if old_raw.status != Status::Archived && status == Status::Archived {
        tx.event_for(
        "project.archived",
        json!({"id": id, "project_id": id, "reason": project.archived_reason}),
        &Audience::new().project(id),
    )?;
    } else if old_raw.status == Status::Archived && status != Status::Archived {
        tx.event_for(
        "project.unarchived",
        json!({"id": id, "project_id": id}),
        &Audience::new().project(id),
    )?;
    } else {
        tx.event_for(
        "project.updated",
        json!({"id": id, "project_id": id}),
        &Audience::new().project(id),
    )?;
    }
    Ok(project)
}

pub fn archive(tx: &Tx, user: &User, id: i64, reason: Option<String>) -> Result<Project> {
    let raw = visible(tx, user, id)?;
    if !(can_archive(user) || raw.created_by == Some(user.id)) {
        return Err(Error::forbidden());
    }
    if raw.status == Status::Archived {
        return project_view(tx, raw, user);
    }
    let before = project_view(tx, raw, user)?;
    let now = tx.now();
    let reason = rules::clean_text(reason);
    tx.execute(
        "UPDATE projects SET status = 'archived', archived_at = ?1, archived_by = ?2, archived_reason = ?3,
             updated_at = ?1 WHERE id = ?4",
        params![now, user.id, reason, id],
    )?;
    let raw = raw_by_id(tx, id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    let project = project_view(tx, raw, user)?;
    tx.log(
        Change::new("archived", "project", id, &project.name)
            .before(&before)
            .after(&project),
    )?;
    tx.event_for(
        "project.archived",
        json!({"id": id, "project_id": id, "reason": project.archived_reason}),
        &Audience::new().project(id),
    )?;
    Ok(project)
}

pub fn unarchive(tx: &Tx, user: &User, id: i64) -> Result<Project> {
    let raw = visible(tx, user, id)?;
    if !(can_archive(user) || raw.created_by == Some(user.id)) {
        return Err(Error::forbidden());
    }
    if raw.status == Status::Active && raw.archived_at.is_none() {
        return project_view(tx, raw, user);
    }
    let before = project_view(tx, raw, user)?;
    let now = tx.now();
    tx.execute(
        "UPDATE projects SET status = 'active', archived_at = NULL, archived_by = NULL, archived_reason = NULL,
             updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let raw = raw_by_id(tx, id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    let project = project_view(tx, raw, user)?;
    tx.log(
        Change::new("unarchived", "project", id, &project.name)
            .before(&before)
            .after(&project),
    )?;
    tx.event_for(
        "project.unarchived",
        json!({"id": id, "project_id": id}),
        &Audience::new().project(id),
    )?;
    Ok(project)
}

/// Activate or deactivate a project (old activate/deactivate routes).
pub fn set_status(tx: &Tx, user: &User, id: i64, status: Status) -> Result<Project> {
    let raw = visible(tx, user, id)?;
    if !can_edit_api(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    if status == Status::Archived {
        return archive(tx, user, id, None);
    }
    if raw.status == status {
        return project_view(tx, raw, user);
    }
    let before = project_view(tx, raw, user)?;
    let now = tx.now();
    let action = match status {
        Status::Active => "activated",
        Status::Inactive => "deactivated",
        Status::Archived => "archived",
    };
    if status == Status::Active {
        tx.execute(
            "UPDATE projects SET status = 'active', archived_at = NULL, archived_by = NULL, archived_reason = NULL,
                 updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
    } else {
        tx.execute(
            "UPDATE projects SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status, now, id],
        )?;
    }
    let raw = raw_by_id(tx, id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    let project = project_view(tx, raw, user)?;
    tx.log(
        Change::new(action, "project", id, &project.name)
            .before(&before)
            .after(&project),
    )?;
    if before.status == Status::Archived && status != Status::Archived {
        tx.event_for(
        "project.unarchived",
        json!({"id": id, "project_id": id}),
        &Audience::new().project(id),
    )?;
    } else {
        tx.event_for(
        "project.updated",
        json!({"id": id, "project_id": id}),
        &Audience::new().project(id),
    )?;
    }
    Ok(project)
}

pub fn delete_children(tx: &Tx, id: i64) -> Result<()> {
    // Rows of other areas that point at this project. The old program deleted them with it.
    tx.execute(
        "DELETE FROM task_assignees WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1)",
        [id],
    )?;
    tx.execute(
        "DELETE FROM task_checklist_items WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1)",
        [id],
    )?;
    tx.execute(
        "DELETE FROM task_dependencies WHERE task_id IN (SELECT id FROM tasks WHERE project_id = ?1)
            OR depends_on_id IN (SELECT id FROM tasks WHERE project_id = ?1)",
        [id],
    )?;
    tx.execute("DELETE FROM tasks WHERE project_id = ?1", [id])?;
    tx.execute("DELETE FROM project_costs WHERE project_id = ?1", [id])?;
    tx.execute(
        "DELETE FROM recurring_project_costs WHERE project_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM project_fees WHERE project_id = ?1", [id])?;
    tx.execute("DELETE FROM extra_goods WHERE project_id = ?1", [id])?;
    tx.execute(
        "DELETE FROM project_attachments WHERE project_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM project_members WHERE project_id = ?1", [id])?;
    tx.execute("DELETE FROM rate_overrides WHERE project_id = ?1", [id])?;
    tx.execute(
        "DELETE FROM user_favorite_projects WHERE project_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM milestones WHERE project_id = ?1", [id])?;
    tx.execute("DELETE FROM comments WHERE project_id = ?1", [id])?;
    tx.execute(
        "DELETE FROM project_stock_allocations WHERE project_id = ?1",
        [id],
    )?;
    Ok(())
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let raw = visible(tx, user, id)?;
    if !can_delete(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    if has_billed_fee(tx, id)? {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "has_billed_fees",
            "Cannot delete project with a fee on a bill",
        ));
    }
    let entries: i64 = tx.query_row(
        "SELECT count(*) FROM time_entries WHERE project_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if entries > 0 {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "has_time_entries",
            "Cannot delete project with existing time entries",
        ));
    }
    let project = project_view(tx, raw, user)?;
    tx.execute(
        "UPDATE invoices SET project_id = NULL WHERE project_id = ?1",
        [id],
    )?;
    delete_children(tx, id)?;
    tx.execute("DELETE FROM projects WHERE id = ?1", [id])?;
    tx.log(Change::deleted("project", id, &project.name).before(&project))?;
    tx.event_for(
        "project.deleted",
        json!({"id": id, "project_id": id}),
        &Audience::new().project(id),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Members
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectMember {
    pub user_id: i64,
    pub username: String,
    pub full_name: Option<String>,
    pub role: String,
}

#[derive(Debug, Clone, serde::Deserialize, TS)]
pub struct MemberInput {
    pub user_id: i64,
    #[serde(default)]
    pub role: Option<String>,
}

pub fn members(r: &Reader, project_id: i64) -> Result<Vec<ProjectMember>> {
    let mut q = r.prepare(
        "SELECT m.user_id, u.username, u.full_name, m.role
         FROM project_members m JOIN users u ON u.id = m.user_id
         WHERE m.project_id = ?1 ORDER BY u.username",
    )?;
    let rows = q.query_map([project_id], |x| {
        Ok(ProjectMember {
            user_id: x.get(0)?,
            username: x.get(1)?,
            full_name: x.get(2)?,
            role: x.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn set_members(
    tx: &Tx,
    user: &User,
    project_id: i64,
    list: &[MemberInput],
) -> Result<Vec<ProjectMember>> {
    let raw = visible(tx, user, project_id)?;
    if !can_edit_api(user, raw.created_by) {
        return Err(Error::forbidden());
    }
    let mut old_roles: std::collections::BTreeMap<i64, String> = std::collections::BTreeMap::new();
    {
        let mut q =
            tx.prepare("SELECT user_id, role FROM project_members WHERE project_id = ?1")?;
        for row in q.query_map([project_id], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?))
        })? {
            let (uid, role) = row?;
            old_roles.insert(uid, role);
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut clean = Vec::new();
    for member in list {
        if !seen.insert(member.user_id) {
            return Err(Error::field("members", "A person is in the list twice."));
        }
        let exists: Option<i64> = tx
            .query_row(
                "SELECT is_active FROM users WHERE id = ?1",
                [member.user_id],
                |x| x.get(0),
            )
            .optional()?;
        match exists {
            None => {
                return Err(Error::field(
                    "members",
                    format!("User {} was not found.", member.user_id),
                ));
            }
            Some(0) => {
                return Err(Error::field(
                    "members",
                    format!("User {} is turned off.", member.user_id),
                ));
            }
            Some(_) => {}
        }
        let role = rules::clean_text(member.role.clone())
            .or_else(|| old_roles.get(&member.user_id).cloned())
            .unwrap_or_else(|| "member".to_owned());
        if role.chars().count() > 50 {
            return Err(Error::field(
                "members",
                "A role can be at most 50 characters.",
            ));
        }
        clean.push((member.user_id, role));
    }
    tx.execute(
        "DELETE FROM project_members WHERE project_id = ?1",
        [project_id],
    )?;
    for (user_id, role) in &clean {
        tx.execute(
            "INSERT INTO project_members (project_id, user_id, role) VALUES (?1, ?2, ?3)",
            params![project_id, user_id, role],
        )?;
    }
    let after = members(tx, project_id)?;
    tx.log(
        Change::updated("project", project_id, &raw.name)
            .describe(format!("Changed who may track time on \"{}\"", raw.name))
            .after(&after),
    )?;
    tx.event_for(
        "project.updated",
        json!({"id": project_id, "project_id": project_id}),
        &Audience::new().project(project_id),
    )?;
    Ok(after)
}

/// May this person track time on this project? (Line 43.)
///
/// No members = everybody who may log time on the project. With members, only they.
/// Archived projects take no new time; admins always may.
pub fn may_track(c: &Connection, user_id: i64, project_id: i64) -> Result<bool> {
    let Some(user) = User::load(c, user_id)? else {
        return Ok(false);
    };
    let active: Option<i64> = c
        .query_row(
            "SELECT is_active FROM users WHERE id = ?1",
            [user_id],
            |x| x.get(0),
        )
        .optional()?;
    if active != Some(1) {
        return Ok(false);
    }
    let Some(raw) = raw_by_id(c, project_id)? else {
        return Ok(false);
    };
    if raw.status != Status::Active {
        return Ok(false);
    }
    if let Some(allowed) = user.time_project_ids(c)?
        && !allowed.contains(&project_id)
    {
        return Ok(false);
    }
    if user.is_admin {
        return Ok(true);
    }
    let count: i64 = c.query_row(
        "SELECT count(*) FROM project_members WHERE project_id = ?1",
        [project_id],
        |x| x.get(0),
    )?;
    if count == 0 {
        return Ok(true);
    }
    let member: i64 = c.query_row(
        "SELECT count(*) FROM project_members WHERE project_id = ?1 AND user_id = ?2",
        params![project_id, user_id],
        |x| x.get(0),
    )?;
    Ok(member > 0)
}

/// Active projects this person may track time on.
pub fn trackable(r: &Reader, user: &User) -> Result<Vec<Project>> {
    let allowed = user.time_project_ids(r)?;
    let mut filter = Filter::new();
    filter.and("p.status = 'active'");
    if let Some(ids) = &allowed {
        if ids.is_empty() {
            filter.and("0=1");
        } else {
            let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            filter.and(format!("p.id IN ({list})"));
        }
    }
    let query = ListQuery {
        page: Some(1),
        per_page: Some(100),
        sort: Some("-last_used_at".to_owned()),
        q: None,
    };
    let raw_page = list(r, user, &SPEC, &query, filter, read_raw)?;
    let mut out = Vec::new();
    for raw in raw_page.items {
        if may_track(r, user.id, raw.id)? {
            out.push(project_view(r, raw, user)?);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Duplicate (line 44)
// ---------------------------------------------------------------------------

fn duplicate_free_name(c: &Connection, client_id: i64, name: &str) -> Result<String> {
    let base = format!("{name} (copy)");
    let mut candidate = base.clone();
    let mut n = 2;
    loop {
        let taken: i64 = c.query_row(
            "SELECT count(*) FROM projects WHERE client_id = ?1 AND name = ?2",
            params![client_id, candidate],
            |x| x.get(0),
        )?;
        if taken == 0 {
            return Ok(candidate);
        }
        candidate = format!("{base} {n}");
        n += 1;
    }
}

fn duplicate_free_code(c: &Connection, code: &str) -> Result<Option<String>> {
    let mut n = 2;
    loop {
        let suffix = format!("-{n}");
        let base: String = code
            .chars()
            .take(20usize.saturating_sub(suffix.chars().count()))
            .collect();
        let candidate = format!("{base}{suffix}");
        let taken: i64 = c.query_row(
            "SELECT count(*) FROM projects WHERE code = ?1",
            [&candidate],
            |x| x.get(0),
        )?;
        if taken == 0 {
            return Ok(Some(candidate));
        }
        n += 1;
        if n > 9999 {
            return Ok(None);
        }
    }
}

/// Copy a project with its tasks, prices, members, fees and budgets; not its hours or bills.
pub fn duplicate(tx: &Tx, user: &User, id: i64) -> Result<Project> {
    let source = visible(tx, user, id)?;
    if !(user.is_admin || user.can("create_projects")) {
        return Err(Error::forbidden());
    }
    let name = duplicate_free_name(tx, source.client_id, &source.name)?;
    let code = match &source.code {
        Some(code) => duplicate_free_code(tx, code)?,
        None => None,
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO projects (name, client_id, quote_id, description, billable, is_fixed_fee, hourly_rate,
             billing_ref, last_hours_layout, last_line_template, code, status, estimated_hours,
             budget_amount, budget_threshold_percent, custom_fields, created_at, updated_at, created_by, color)
         VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'active', ?11, ?12, ?13, ?14, ?15, ?15, ?16, ?17)",
        params![
            name,
            source.client_id,
            source.description,
            source.billable,
            source.is_fixed_fee,
            source.hourly_rate,
            source.billing_ref,
            None::<String>,
            None::<String>,
            code,
            source.estimated_hours,
            source.budget_amount,
            source.budget_threshold_percent,
            source.custom_fields,
            now,
            user.id,
            source.color,
        ],
    )?;
    let new_id = tx.last_insert_rowid();

    // Tasks, with who was assigned to each.
    struct TaskRow {
        id: i64,
        name: String,
        description: Option<String>,
        priority: String,
        estimated_hours: Option<Dec4>,
        hourly_rate: Option<Dec4>,
        due_date: Option<Date>,
        color: Option<String>,
        tags: Option<String>,
        custom_fields: Option<String>,
        external_ref: Option<String>,
    }
    let mut q = tx.prepare(
        "SELECT id, name, description, priority, estimated_hours, hourly_rate, due_date, color, tags,
                custom_fields, external_ref
         FROM tasks WHERE project_id = ?1 ORDER BY id",
    )?;
    let tasks: Vec<TaskRow> = q
        .query_map([id], |x| {
            Ok(TaskRow {
                id: x.get(0)?,
                name: x.get(1)?,
                description: x.get(2)?,
                priority: x.get(3)?,
                estimated_hours: x.get(4)?,
                hourly_rate: x.get(5)?,
                due_date: x.get(6)?,
                color: x.get(7)?,
                tags: x.get(8)?,
                custom_fields: x.get(9)?,
                external_ref: x.get(10)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    drop(q);
    for task in tasks {
        tx.execute(
            "INSERT INTO tasks (project_id, name, description, status, priority, estimated_hours, hourly_rate,
                 due_date, created_by, created_at, updated_at, color, tags, custom_fields, external_ref, milestone_id)
             VALUES (?1, ?2, ?3, 'todo', ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11, ?12, ?13, NULL)",
            params![
                new_id,
                task.name,
                task.description,
                task.priority,
                task.estimated_hours,
                task.hourly_rate,
                task.due_date,
                user.id,
                now,
                task.color,
                task.tags,
                task.custom_fields,
                task.external_ref,
            ],
        )?;
        let new_task_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO task_assignees (task_id, user_id, created_at)
             SELECT ?1, user_id, ?2 FROM task_assignees WHERE task_id = ?3",
            params![new_task_id, now, task.id],
        )?;
    }

    // Rate overrides.
    tx.execute(
        "INSERT INTO rate_overrides (project_id, user_id, hourly_rate, effective_from, effective_to, created_at, updated_at)
         SELECT ?1, user_id, hourly_rate, effective_from, effective_to, ?2, ?2 FROM rate_overrides WHERE project_id = ?3",
        params![new_id, now, id],
    )?;

    // Members.
    tx.execute(
        "INSERT INTO project_members (project_id, user_id, role)
         SELECT ?1, user_id, role FROM project_members WHERE project_id = ?2",
        params![new_id, id],
    )?;

    // Fees, unbilled in the copy (they belong to no bill).
    tx.execute(
        "INSERT INTO project_fees (project_id, name, fee_date, amount, created_by, created_at)
         SELECT ?1, name, fee_date, amount, ?2, ?3 FROM project_fees WHERE project_id = ?4",
        params![new_id, user.id, now, id],
    )?;

    let raw = raw_by_id(tx, new_id)?.ok_or_else(|| Error::internal("copy not saved"))?;
    let project = project_view(tx, raw, user)?;
    tx.log(
        Change::created("project", new_id, &project.name)
            .describe(format!("Copied project \"{}\"", source.name))
            .after(&project),
    )?;
    tx.event_for(
        "project.created",
        json!({"id": new_id, "project_id": new_id, "client_id": source.client_id, "copied_from": id}),
        &Audience::new().project(new_id),
    )?;
    Ok(project)
}

// ---------------------------------------------------------------------------
// Reprice unbilled hours
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct RepriceResult {
    pub checked: i64,
    pub changed: i64,
    pub no_rate: i64,
    pub skipped_billed: i64,
    pub old_amount: Dec4,
    pub new_amount: Dec4,
}

fn active_link(c: &Connection, entry_id: i64) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoice_time_links WHERE time_entry_id = ?1 AND released_at IS NULL)",
        [entry_id],
        |x| x.get::<_, i64>(0),
    )? != 0)
}

/// Give every unbilled entry of one project the configured price of today's settings (old reprice_unbilled).
pub fn reprice_unbilled(tx: &Tx, project_id: i64, dry_run: bool) -> Result<RepriceResult> {
    let raw = raw_by_id(tx, project_id)?.ok_or_else(|| Error::not_found("Project not found"))?;
    let mut q = tx.prepare(
        "SELECT id, user_id, client_id, task_id, work_date, coalesce(duration_seconds, 0), billable_rate, billable, paid
         FROM time_entries WHERE project_id = ?1 ORDER BY id",
    )?;
    let entries = q
        .query_map([project_id], |x| {
            Ok(EntryRate {
                id: x.get(0)?,
                user_id: x.get(1)?,
                client_id: x.get(2)?,
                task_id: x.get(3)?,
                work_date: x.get(4)?,
                duration_seconds: x.get(5)?,
                billable_rate: x.get(6)?,
                billable: x.get(7)?,
                paid: x.get(8)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut result = RepriceResult {
        checked: 0,
        changed: 0,
        no_rate: 0,
        skipped_billed: 0,
        old_amount: Dec4::ZERO,
        new_amount: Dec4::ZERO,
    };
    let now = tx.now();
    for e in &entries {
        result.checked += 1;
        if e.paid || active_link(tx, e.id)? {
            result.skipped_billed += 1;
            continue;
        }
        let (configured, found) = configured_rate(tx, &raw, e)?;
        let hours = if e.billable {
            hours_of(e.duration_seconds)?
        } else {
            Dec4::ZERO
        };
        if !found {
            result.no_rate += 1;
            continue;
        }
        let new_rate = configured.round_to(2)?;
        let old_rate = match e.billable_rate {
            Some(rate) => rate.round_to(2)?,
            None => new_rate,
        };
        if !hours.is_zero() {
            result.old_amount = result.old_amount.add(hours.mul(old_rate)?)?;
            result.new_amount = result.new_amount.add(hours.mul(new_rate)?)?;
        }
        let differs = match e.billable_rate {
            Some(stored) => stored != configured,
            None => true,
        };
        if differs {
            result.changed += 1;
            if !dry_run {
                tx.execute(
                    "UPDATE time_entries SET billable_rate = ?1, updated_at = ?2 WHERE id = ?3",
                    params![configured, now, e.id],
                )?;
            }
        }
    }
    result.old_amount = result.old_amount.round_to(2)?;
    result.new_amount = result.new_amount.round_to(2)?;
    if !dry_run && result.changed > 0 {
        tx.log(
            Change::new("repriced", "project", project_id, &raw.name)
                .describe(format!(
                    "Used the current prices for {} unbilled time entries on \"{}\"",
                    result.changed, raw.name
                ))
                .after(&result),
        )?;
    }
    Ok(result)
}

/// The price of one entry: its saved rate (to cents) else the configured rate.
pub fn entry_rate(r: &Reader, raw: &RawProject, e: &EntryRate) -> Result<(Dec4, bool)> {
    match e.billable_rate {
        Some(rate) => Ok((rate.round_to(2)?, true)),
        None => configured_rate(r, raw, e),
    }
}

/// The billable entries of a project (end_time set, billable = 1).
pub fn billable_entries(r: &Reader, raw: &RawProject, budget: bool) -> Result<Vec<EntryRate>> {
    entry_rows(r, raw.id, budget)
}
