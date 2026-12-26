//! Costs of a project other than hours (`project_costs`), and what may happen to one that is billed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::Value;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectCost {
    pub id: i64,
    pub project_id: i64,
    pub user_id: i64,
    pub description: String,
    pub category: String,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub amount: Dec4,
    pub currency_code: String,
    pub billable: bool,
    pub invoiced: bool,
    pub invoice_id: Option<i64>,
    pub invoice_item_id: Option<i64>,
    pub recurring_cost_id: Option<i64>,
    pub cost_date: Date,
    pub notes: Option<String>,
    pub receipt_path: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub project: Option<String>,
    pub user: Option<String>,
}

const SELECT: &str = "SELECT c.id, c.project_id, c.user_id, c.description, c.category, c.category_id,
    coalesce(e.name, c.category), c.amount, c.currency_code, c.billable, c.invoiced, c.invoice_id, c.invoice_item_id,
    c.recurring_cost_id, c.cost_date, c.notes, c.receipt_path, c.created_at, c.updated_at, p.name, u.username
    FROM project_costs c LEFT JOIN expense_categories e ON e.id = c.category_id
    LEFT JOIN projects p ON p.id = c.project_id LEFT JOIN users u ON u.id = c.user_id";

fn read(x: &Row) -> twb_core::rusqlite::Result<ProjectCost> {
    Ok(ProjectCost {
        id: x.get(0)?,
        project_id: x.get(1)?,
        user_id: x.get(2)?,
        description: x.get(3)?,
        category: x.get(4)?,
        category_id: x.get(5)?,
        category_name: x.get(6)?,
        amount: x.get(7)?,
        currency_code: x.get(8)?,
        billable: x.get(9)?,
        invoiced: x.get(10)?,
        invoice_id: x.get(11)?,
        invoice_item_id: x.get(12)?,
        recurring_cost_id: x.get(13)?,
        cost_date: x.get(14)?,
        notes: x.get(15)?,
        receipt_path: x.get(16)?,
        created_at: x.get(17)?,
        updated_at: x.get(18)?,
        project: x.get(19)?,
        user: x.get(20)?,
    })
}

pub fn get(r: &Reader, id: i64) -> Result<ProjectCost> {
    r.query_row(&format!("{SELECT} WHERE c.id = ?1"), [id], read)
        .optional()?
        .ok_or_else(|| Error::not_found("Project cost not found"))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Which {
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub user_id: Option<i64>,
    pub billable_only: Option<String>,
    pub category_id: Option<i64>,
    pub category: Option<String>,
}

/// The `WHERE` of one project's costs. A date that is not a date is left out, as before.
fn filter(project_id: i64, which: &Which) -> (String, Vec<Value>) {
    let mut sql = "c.project_id = ?".to_owned();
    let mut values = vec![Value::Integer(project_id)];
    let mut add = |clause: &str, value: Value| {
        sql.push_str(" AND ");
        sql.push_str(clause);
        values.push(value);
    };
    let date = |t: &Option<String>| t.as_deref().and_then(|t| Date::parse(t).ok());
    if let Some(d) = date(&which.start_date) {
        add("c.cost_date >= ?", Value::Text(d.to_string()));
    }
    if let Some(d) = date(&which.end_date) {
        add("c.cost_date <= ?", Value::Text(d.to_string()));
    }
    if let Some(u) = which.user_id {
        add("c.user_id = ?", Value::Integer(u));
    }
    if let Some(id) = which.category_id {
        add("c.category_id = ?", Value::Integer(id));
    } else if let Some(c) = which.category.as_ref().filter(|c| !c.is_empty()) {
        add(
            "twb_lower(c.category) = twb_lower(?)",
            Value::Text(c.clone()),
        );
    }
    if which
        .billable_only
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    {
        sql.push_str(" AND c.billable = 1");
    }
    (sql, values)
}

/// A project's costs, newest first.
pub fn of_project(r: &Reader, project_id: i64, which: &Which) -> Result<Vec<ProjectCost>> {
    let (sql, values) = filter(project_id, which);
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE {sql} ORDER BY c.cost_date DESC, c.created_at DESC, c.id DESC"
    ))?;
    let rows = q.query_map(params_from_iter(&values), read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CategoryTotal {
    pub category: String,
    pub category_id: Option<i64>,
    pub total_amount: Dec4,
    pub count: i64,
}

/// Costs grouped by the linked category, else by the old category text (any case).
pub fn by_category(costs: &[ProjectCost]) -> Result<Vec<CategoryTotal>> {
    let mut groups = BTreeMap::<(Option<i64>, String), CategoryTotal>::new();
    for c in costs {
        let key = match c.category_id {
            Some(id) => (Some(id), String::new()),
            None => (None, c.category.to_lowercase()),
        };
        let group = groups.entry(key).or_insert_with(|| CategoryTotal {
            category: c.category_name.clone(),
            category_id: c.category_id,
            total_amount: Dec4::ZERO,
            count: 0,
        });
        group.total_amount = group.total_amount.add(c.amount)?;
        group.count += 1;
    }
    Ok(groups.into_values().collect())
}

pub fn total(costs: &[ProjectCost]) -> Result<Dec4> {
    Dec4::sum(costs.iter().map(|c| c.amount))
}

pub fn total_billable(costs: &[ProjectCost]) -> Result<Dec4> {
    Dec4::sum(costs.iter().filter(|c| c.billable).map(|c| c.amount))
}

/// Every cost a person logged, newest first (for the export of a person's data).
pub fn of_user(r: &Reader, user_id: i64) -> Result<Vec<ProjectCost>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE c.user_id = ?1 ORDER BY c.cost_date DESC, c.id DESC"
    ))?;
    let rows = q.query_map([user_id], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The billable costs of a project that are on no bill.
pub fn unbilled(r: &Reader, project_id: i64) -> Result<Vec<ProjectCost>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE c.project_id = ?1 AND c.billable = 1 AND c.invoiced = 0 ORDER BY c.cost_date DESC, c.id DESC"
    ))?;
    let rows = q.query_map([project_id], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// A field that is `None` is not sent. Numbers come as a number or text.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct CostInput {
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub category_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub category: Option<String>,
    #[serde(default)]
    #[ts(optional, type = "string")]
    pub amount: Option<serde_json::Value>,
    #[serde(default)]
    #[ts(optional)]
    pub cost_date: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub billable: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub notes: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub currency_code: Option<String>,
}

pub(crate) fn amount(value: &serde_json::Value) -> Result<Dec4> {
    let bad = || Error::field("amount", "Invalid amount");
    let text = match value {
        serde_json::Value::String(s) => s.trim().to_owned(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return Err(bad()),
    };
    let amount = Dec4::parse(&text).map_err(|_| bad())?.round_to(2)?;
    if amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be positive"));
    }
    Ok(amount)
}

fn day(text: &str) -> Result<Date> {
    Date::parse(text.trim()).map_err(|_| Error::field("cost_date", "Invalid date format"))
}

fn currency(text: &str) -> Result<String> {
    let code = text.trim().to_ascii_uppercase();
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(code)
    } else {
        Err(Error::field(
            "currency_code",
            "A currency has three letters, like EUR.",
        ))
    }
}

pub(crate) fn clean(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// The category as stored: the id of the linked category and its short text. An id wins; a text that
/// matches no category is kept as text only, so older callers keep working. An inactive category is
/// taken only when the record already has it.
pub(crate) fn category(
    r: &Reader,
    id: Option<i64>,
    text: Option<&str>,
    current: Option<i64>,
) -> Result<(Option<i64>, String)> {
    let key = "coalesce(nullif(code, ''), twb_lower(replace(name, ' ', '_')))";
    if let Some(id) = id {
        return r
            .query_row(
                &format!("SELECT id, {key} FROM expense_categories WHERE id = ?1 AND (is_active = 1 OR id IS ?2)"),
                params![id, current],
                |x| Ok((x.get(0)?, x.get::<_, String>(1)?)),
            )
            .optional()?
            .map(|(id, key): (i64, String)| (Some(id), key.chars().take(50).collect()))
            .ok_or_else(|| Error::field("category", "Please select a valid category"));
    }
    let value = clean(text).ok_or_else(|| Error::field("category", "Category is required"))?;
    let found: Option<(i64, String)> = r
        .query_row(
            &format!(
                "SELECT id, {key} FROM expense_categories WHERE twb_lower(code) = twb_lower(?1) OR twb_lower(name) = twb_lower(?1) LIMIT 1"
            ),
            [&value],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    Ok(match found {
        Some((id, key)) => (Some(id), key.chars().take(50).collect()),
        None => (None, value.chars().take(50).collect()),
    })
}

fn missing(input: &CostInput) -> Result<()> {
    let empty = |t: &Option<String>| clean(t.as_deref()).is_none();
    let mut gone = Vec::new();
    if empty(&input.description) {
        gone.push("description");
    }
    if input.category_id.is_none() && empty(&input.category) {
        gone.push("category");
    }
    if matches!(&input.amount, None | Some(serde_json::Value::Null))
        || input.amount.as_ref().and_then(|v| v.as_str()) == Some("")
    {
        gone.push("amount");
    }
    if empty(&input.cost_date) {
        gone.push("cost_date");
    }
    if gone.is_empty() {
        return Ok(());
    }
    let mut error = Error::invalid(format!("Missing required fields: {}", gone.join(", ")));
    for name in gone {
        error = error.and_field(name, "This field is required.");
    }
    Err(error)
}

pub fn create(tx: &Tx, project_id: i64, user_id: i64, input: &CostInput) -> Result<ProjectCost> {
    missing(input)?;
    let amount = amount(input.amount.as_ref().unwrap_or(&serde_json::Value::Null))?;
    let date = day(input.cost_date.as_deref().unwrap_or_default())?;
    let code = match clean(input.currency_code.as_deref()) {
        Some(c) => currency(&c)?,
        None => crate::currency_for(tx, Some(project_id), None)?,
    };
    let (category_id, text) = category(tx, input.category_id, input.category.as_deref(), None)?;
    let description: String = clean(input.description.as_deref())
        .unwrap_or_default()
        .chars()
        .take(500)
        .collect();
    tx.execute(
        "INSERT INTO project_costs (project_id, user_id, description, category, category_id, amount, currency_code,
            billable, invoiced, cost_date, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?10, ?11, ?11)",
        params![
            project_id,
            user_id,
            description,
            text,
            category_id,
            amount,
            code,
            input.billable.unwrap_or(true),
            date,
            clean(input.notes.as_deref()),
            tx.now()
        ],
    )?;
    let cost = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("project_cost", cost.id, &cost.description).after(&cost))?;
    tx.event_for(
        "project_cost.created",
        serde_json::json!({"id": cost.id, "project_id": project_id}),
        &Audience::new().project(project_id),
    )?;
    Ok(cost)
}

/// Stores (or clears) the supplier's bill file of a project cost.
pub fn set_receipt_path(tx: &Tx, id: i64, path: Option<&str>) -> Result<()> {
    tx.execute(
        "UPDATE project_costs SET receipt_path = ?1, updated_at = ?2 WHERE id = ?3",
        params![path, tx.now(), id],
    )?;
    Ok(())
}

/// The number of the bill that was issued with this cost on it (not a draft, not cancelled).
pub fn issued_bill(r: &Reader, cost_id: i64) -> Result<Option<String>> {
    Ok(r.query_row(
        "SELECT i.invoice_number FROM project_costs c JOIN invoices i ON i.id = c.invoice_id
         WHERE c.id = ?1 AND i.status NOT IN ('draft', 'cancelled')",
        [cost_id],
        |x| x.get(0),
    )
    .optional()?)
}

fn locked(number: &str) -> Error {
    Error {
        code: "cost_invoiced",
        ..Error::conflict(format!(
            "This cost is on invoice {number}, which was issued: its amount, currency, date, project and billable \
             flag cannot change, and it cannot be deleted or rejected. Cancel the invoice first."
        ))
    }
}

/// The old web pages let the person who logged a cost and admins change it; a project manager too.
fn may_change(cost: &ProjectCost, user: &User) -> Result<()> {
    if user.is_admin || cost.user_id == user.id || user.can("manage_project_costs") {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

pub fn update(tx: &Tx, user: &User, id: i64, input: &CostInput) -> Result<ProjectCost> {
    let old = get(tx, id)?;
    may_change(&old, user)?;
    let new_amount = input.amount.as_ref().map(amount).transpose()?;
    let new_date = clean(input.cost_date.as_deref())
        .map(|t| day(&t))
        .transpose()?;
    let new_code = clean(input.currency_code.as_deref())
        .map(|c| currency(&c))
        .transpose()?;
    if let Some(number) = issued_bill(tx, id)? {
        let changes = new_amount.is_some_and(|a| a != old.amount)
            || new_date.is_some_and(|d| d != old.cost_date)
            || input.billable.is_some_and(|b| b != old.billable)
            || new_code.as_ref().is_some_and(|c| *c != old.currency_code);
        if changes {
            return Err(locked(&number));
        }
    }
    let (category_id, text) =
        if input.category_id.is_some() || clean(input.category.as_deref()).is_some() {
            category(
                tx,
                input.category_id,
                input.category.as_deref(),
                old.category_id,
            )?
        } else {
            (old.category_id, old.category.clone())
        };
    let description: String = match &input.description {
        Some(d) => clean(Some(d))
            .ok_or_else(|| Error::field("description", "This field is required."))?
            .chars()
            .take(500)
            .collect(),
        None => old.description.clone(),
    };
    let notes = match &input.notes {
        Some(n) => clean(Some(n)),
        None => old.notes.clone(),
    };
    tx.execute(
        "UPDATE project_costs SET description = ?1, category = ?2, category_id = ?3, amount = ?4, currency_code = ?5,
            billable = ?6, cost_date = ?7, notes = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            description,
            text,
            category_id,
            new_amount.unwrap_or(old.amount),
            new_code.unwrap_or_else(|| old.currency_code.clone()),
            input.billable.unwrap_or(old.billable),
            new_date.unwrap_or(old.cost_date),
            notes,
            tx.now(),
            id
        ],
    )?;
    let cost = get(tx, id)?;
    tx.log(
        Change::updated("project_cost", id, &cost.description)
            .before(&old)
            .after(&cost),
    )?;
    tx.event_for(
        "project_cost.updated",
        serde_json::json!({"id": id, "project_id": cost.project_id}),
        &Audience::new().project(cost.project_id),
    )?;
    Ok(cost)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    may_change(&old, user)?;
    if let Some(number) = issued_bill(tx, id)? {
        return Err(locked(&number));
    }
    if old.invoiced && old.invoice_id.is_some() {
        return Err(Error {
            code: "cost_invoiced",
            ..Error::conflict("Cannot delete cost that has been invoiced")
        });
    }
    tx.execute("DELETE FROM project_costs WHERE id = ?1", [id])?;
    tx.log(Change::deleted("project_cost", id, &old.description).before(&old))?;
    tx.event_for(
        "project_cost.deleted",
        serde_json::json!({"id": id, "project_id": old.project_id}),
        &Audience::new().project(old.project_id),
    )
}

/// The cost of a cost template that repeats, made today. The template's next date is moved by the
/// area that owns the templates.
pub fn create_from_recurring(tx: &Tx, recurring_id: i64) -> Result<ProjectCost> {
    let today = tx.today()?;
    let done = tx.execute(
        "INSERT INTO project_costs (project_id, user_id, description, category, category_id, amount, currency_code,
            billable, invoiced, recurring_cost_id, cost_date, notes, created_at, updated_at)
         SELECT project_id, user_id, description, category, category_id, amount, currency_code, billable, 0, id, ?2,
            'Generated from recurring cost #' || id, ?3, ?3 FROM recurring_project_costs WHERE id = ?1",
        params![recurring_id, today, tx.now()],
    )?;
    if done == 0 {
        return Err(Error::not_found("Recurring cost not found"));
    }
    let cost = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("project_cost", cost.id, &cost.description).after(&cost))?;
    Ok(cost)
}

/// Removes the costs of a project that is deleted.
pub fn delete_for_project(tx: &Tx, project_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "DELETE FROM project_costs WHERE project_id = ?1",
        [project_id],
    )?)
}

/// Posts the cost of a received purchase order to its project; once only. No cost when the amount is
/// not above zero.
pub fn post_purchase_order_cost(
    tx: &Tx,
    project_id: i64,
    po_number: &str,
    received: Date,
    amount: Dec4,
    user_id: i64,
) -> Result<Option<i64>> {
    let description = format!("Purchase Order {po_number}");
    let there: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM project_costs WHERE project_id = ?1 AND description = ?2 AND cost_date = ?3)",
        params![project_id, description, received],
        |x| x.get(0),
    )?;
    if there || amount <= Dec4::ZERO {
        return Ok(None);
    }
    let input = CostInput {
        description: Some(description),
        category: Some("material".into()),
        amount: Some(serde_json::Value::String(amount.to_string())),
        cost_date: Some(received.to_string()),
        ..CostInput::default()
    };
    Ok(Some(create(tx, project_id, user_id, &input)?.id))
}
