//! `expense_categories`, the directory with budgets, and the link helpers that project costs and
//! recurring project costs use (`app/models/expense_category.py`, `app/models/cost_category.py`).

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx};

use crate::rules::{self, Utilization};

/// One row of `expense_categories`, with the utilizations of today when they were asked for.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ExpenseCategory {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub code: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub monthly_budget: Option<Dec4>,
    pub quarterly_budget: Option<Dec4>,
    pub yearly_budget: Option<Dec4>,
    pub budget_threshold_percent: i64,
    pub requires_receipt: bool,
    pub requires_approval: bool,
    pub default_tax_rate: Option<Dec4>,
    pub is_active: bool,
    /// The unit of this category, such as "mile" or "night". With `unit_price` the person types a
    /// quantity and the program works out the amount.
    pub unit: Option<String>,
    pub unit_price: Option<Dec4>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub monthly_utilization: Option<Utilization>,
    pub quarterly_utilization: Option<Utilization>,
    pub yearly_utilization: Option<Utilization>,
}

/// The editable values of a category.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryValues {
    pub name: String,
    pub description: Option<String>,
    pub code: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub monthly_budget: Option<Dec4>,
    pub quarterly_budget: Option<Dec4>,
    pub yearly_budget: Option<Dec4>,
    pub budget_threshold_percent: i64,
    pub requires_receipt: bool,
    pub requires_approval: bool,
    pub default_tax_rate: Option<Dec4>,
    pub is_active: bool,
    pub unit: Option<String>,
    pub unit_price: Option<Dec4>,
}

impl Default for CategoryValues {
    fn default() -> Self {
        CategoryValues {
            name: String::new(),
            description: None,
            code: None,
            color: None,
            icon: None,
            monthly_budget: None,
            quarterly_budget: None,
            yearly_budget: None,
            budget_threshold_percent: 80,
            requires_receipt: true,
            requires_approval: true,
            default_tax_rate: None,
            is_active: true,
            unit: None,
            unit_price: None,
        }
    }
}

const COLUMNS: &str =
    "id, name, description, code, color, icon, monthly_budget, quarterly_budget, yearly_budget,
    budget_threshold_percent, requires_receipt, requires_approval, default_tax_rate, is_active,
    unit, unit_price, created_at, updated_at";

fn read_category(row: &Row) -> twb_core::rusqlite::Result<ExpenseCategory> {
    Ok(ExpenseCategory {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        code: row.get(3)?,
        color: row.get(4)?,
        icon: row.get(5)?,
        monthly_budget: row.get(6)?,
        quarterly_budget: row.get(7)?,
        yearly_budget: row.get(8)?,
        budget_threshold_percent: row.get(9)?,
        requires_receipt: row.get(10)?,
        requires_approval: row.get(11)?,
        default_tax_rate: row.get(12)?,
        is_active: row.get(13)?,
        unit: row.get(14)?,
        unit_price: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
        monthly_utilization: None,
        quarterly_utilization: None,
        yearly_utilization: None,
    })
}

fn missing() -> Error {
    Error::not_found("Expense category not found")
}

pub fn find(r: &Reader, id: i64) -> Result<Option<ExpenseCategory>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM expense_categories WHERE id = ?1"),
        [id],
        read_category,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<ExpenseCategory> {
    find(r, id)?.ok_or_else(missing)
}

/// All categories by name, active only unless `include_inactive`.
pub fn list(r: &Reader, include_inactive: bool) -> Result<Vec<ExpenseCategory>> {
    let sql = if include_inactive {
        format!("SELECT {COLUMNS} FROM expense_categories ORDER BY name")
    } else {
        format!("SELECT {COLUMNS} FROM expense_categories WHERE is_active = 1 ORDER BY name")
    };
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([], read_category)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The active categories, by name (`ExpenseCategory.get_active_categories`).
pub fn active(r: &Reader) -> Result<Vec<ExpenseCategory>> {
    list(r, false)
}

/// The keys of a category that match the legacy `expenses.category` text, lowercased.
fn match_keys(category: &ExpenseCategory) -> Vec<String> {
    let mut keys = vec![rules::legacy_key(&category.name)];
    keys.push(category.name.trim().to_lowercase());
    if let Some(code) = &category.code {
        keys.push(code.trim().to_lowercase());
    }
    keys.retain(|k| !k.is_empty());
    keys.sort();
    keys.dedup();
    keys
}

/// The approved and reimbursed money of this category between two days (`get_spent_amount`).
pub fn spent_between(
    r: &Reader,
    category: &ExpenseCategory,
    start: Date,
    end: Date,
) -> Result<Dec4> {
    let keys = match_keys(category);
    if keys.is_empty() {
        return Ok(Dec4::ZERO);
    }
    let marks = vec!["?"; keys.len()].join(", ");
    let sql = format!(
        "SELECT coalesce(sum(amount + coalesce(tax_amount, 0)), 0) FROM expenses
         WHERE twb_lower(category) IN ({marks}) AND status IN ('approved', 'reimbursed')
           AND expense_date >= ? AND expense_date <= ?"
    );
    let mut values: Vec<Sql> = keys.into_iter().map(Sql::Text).collect();
    values.push(Sql::Text(start.to_string()));
    values.push(Sql::Text(end.to_string()));
    let total: Dec4 = r.query_row(&sql, params_from_iter(values), |row| row.get(0))?;
    Ok(total)
}

/// Budget use of one period of the current day. `None` for an unknown period or without a budget.
pub fn period_utilization(
    r: &Reader,
    category: &ExpenseCategory,
    period: &str,
    today: Date,
) -> Result<Option<Utilization>> {
    let Some(start) = rules::period_start(today, period) else {
        return Ok(None);
    };
    let budget = match period.trim().to_ascii_lowercase().as_str() {
        "monthly" => category.monthly_budget,
        "quarterly" => category.quarterly_budget,
        "yearly" => category.yearly_budget,
        _ => None,
    };
    let Some(budget) = budget else {
        return Ok(None);
    };
    let spent = spent_between(r, category, start, today)?;
    rules::utilization(spent, budget, category.budget_threshold_percent)
}

/// The same category with the monthly, quarterly and yearly use of today filled in.
pub fn with_utilizations(r: &Reader, mut category: ExpenseCategory) -> Result<ExpenseCategory> {
    let today = r.today()?;
    category.monthly_utilization = period_utilization(r, &category, "monthly", today)?;
    category.quarterly_utilization = period_utilization(r, &category, "quarterly", today)?;
    category.yearly_utilization = period_utilization(r, &category, "yearly", today)?;
    Ok(category)
}

/// Active categories over their threshold for the period (`get_categories_over_budget`).
pub fn over_budget(r: &Reader, period: &str) -> Result<Vec<(ExpenseCategory, Utilization)>> {
    let today = r.today()?;
    let mut out = Vec::new();
    for category in active(r)? {
        if let Some(util) = period_utilization(r, &category, period, today)?
            && util.over_threshold
        {
            out.push((category, util));
        }
    }
    Ok(out)
}

/// A category by its code or name, ignoring case (`find_by_key`).
pub fn find_by_key(r: &Reader, value: &str) -> Result<Option<ExpenseCategory>> {
    let key = value.trim().to_lowercase();
    if key.is_empty() {
        return Ok(None);
    }
    let by_code: Option<ExpenseCategory> = r
        .query_row(
            &format!("SELECT {COLUMNS} FROM expense_categories WHERE twb_lower(code) = twb_lower(?1) ORDER BY id LIMIT 1"),
            [&key],
            read_category,
        )
        .optional()?;
    if by_code.is_some() {
        return Ok(by_code);
    }
    Ok(r.query_row(
        &format!(
            "SELECT {COLUMNS} FROM expense_categories WHERE twb_lower(name) = twb_lower(?1) ORDER BY id LIMIT 1"
        ),
        [&key],
        read_category,
    )
    .optional()?)
}

/// The name a category text shows: a directory category matched by code or name, else the text
/// title-cased (`_expense_category_label`).
pub fn display_label(category: &str, directory: &[ExpenseCategory]) -> String {
    let key = category.trim().to_lowercase();
    if key.is_empty() {
        return String::new();
    }
    for entry in directory {
        let code_matches = entry
            .code
            .as_deref()
            .is_some_and(|code| code.to_lowercase() == key);
        if code_matches || entry.name.to_lowercase() == key {
            return entry.name.clone();
        }
    }
    rules::title_case(category)
}

/// The display name of a linked record (`ExpenseCategoryLinkMixin.category_name`).
pub fn linked_name(
    r: &Reader,
    category_id: Option<i64>,
    legacy: Option<&str>,
) -> Result<Option<String>> {
    if let Some(id) = category_id
        && let Some(category) = find(r, id)?
    {
        return Ok(Some(category.name));
    }
    Ok(rules::clean(legacy.map(str::to_owned)))
}

/// A category chosen by id or by text (code or name).
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryLink {
    pub category_id: Option<i64>,
    pub legacy: String,
}

/// Applies a category given as an id or as a string (`set_category_from_input`).
/// A string that matches no category becomes the legacy text only.
pub fn link_from_input(
    r: &Reader,
    category_id: Option<&str>,
    category: Option<&str>,
) -> std::result::Result<CategoryLink, String> {
    if let Some(value) = category_id.map(str::trim).filter(|v| !v.is_empty()) {
        let id: i64 = value
            .parse()
            .map_err(|_| "Invalid category_id".to_owned())?;
        let found = find(r, id)
            .map_err(|e| e.to_string())?
            .ok_or("Category not found")?;
        return Ok(CategoryLink {
            category_id: Some(id),
            legacy: rules::legacy_key(&found.name),
        });
    }
    let value = (category.unwrap_or("")).trim();
    if value.is_empty() {
        return Err("Category is required".to_owned());
    }
    if let Some(found) = find_by_key(r, value).map_err(|e| e.to_string())? {
        return Ok(CategoryLink {
            category_id: Some(found.id),
            legacy: rules::legacy_key(&found.name),
        });
    }
    Ok(CategoryLink {
        category_id: None,
        legacy: value.chars().take(50).collect(),
    })
}

fn check_unique(r: &Reader, values: &CategoryValues, except_id: Option<i64>) -> Result<()> {
    let except = except_id.unwrap_or(0);
    let name_taken: bool = r.query_row(
        "SELECT count(*) > 0 FROM expense_categories WHERE twb_lower(name) = twb_lower(?1) AND id <> ?2",
        params![values.name, except],
        |row| row.get(0),
    )?;
    if name_taken {
        return Err(
            Error::conflict("There is already an expense category with this name.")
                .and_field("name", "This name is already used."),
        );
    }
    if let Some(code) = &values.code {
        let code_taken: bool = r.query_row(
            "SELECT count(*) > 0 FROM expense_categories WHERE twb_lower(code) = twb_lower(?1) AND id <> ?2",
            params![code, except],
            |row| row.get(0),
        )?;
        if code_taken {
            return Err(
                Error::conflict("There is already an expense category with this code.")
                    .and_field("code", "This code is already used."),
            );
        }
    }
    Ok(())
}

pub fn check(r: &Reader, values: &CategoryValues, except_id: Option<i64>) -> Result<()> {
    if values.name.trim().is_empty() {
        return Err(Error::field("name", "Category name is required"));
    }
    if values.name.chars().count() > 100 {
        return Err(Error::field(
            "name",
            "The name is too long. Use 100 characters at most.",
        ));
    }
    if let Some(code) = &values.code
        && code.chars().count() > 20
    {
        return Err(Error::field(
            "code",
            "The code is too long. Use 20 characters at most.",
        ));
    }
    if let Some(unit) = &values.unit
        && unit.chars().count() > 40
    {
        return Err(Error::field(
            "unit",
            "The unit is too long. Use 40 characters at most.",
        ));
    }
    if let Some(price) = values.unit_price
        && price.is_negative()
    {
        return Err(Error::field(
            "unit_price",
            "The unit price cannot be negative.",
        ));
    }
    if values.unit_price.is_some() && values.unit.as_deref().is_none_or(str::is_empty) {
        return Err(Error::field("unit", "Enter the unit, like mile or night."));
    }
    if !(0..=100).contains(&values.budget_threshold_percent) {
        return Err(Error::field(
            "budget_threshold_percent",
            "The alert threshold must be between 0 and 100.",
        ));
    }
    check_unique(r, values, except_id)
}

pub fn create(tx: &Tx, values: CategoryValues) -> Result<ExpenseCategory> {
    check(tx, &values, None)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO expense_categories (name, description, code, color, icon, monthly_budget,
             quarterly_budget, yearly_budget, budget_threshold_percent, requires_receipt, requires_approval,
             default_tax_rate, is_active, unit, unit_price, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)",
        params![
            values.name.trim(),
            values.description,
            values.code,
            values.color,
            values.icon,
            values.monthly_budget,
            values.quarterly_budget,
            values.yearly_budget,
            values.budget_threshold_percent,
            values.requires_receipt,
            values.requires_approval,
            values.default_tax_rate,
            values.is_active,
            values.unit,
            values.unit_price,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let category = with_utilizations(tx, get(tx, id)?)?;
    tx.log(Change::created("expense_category", id, &category.name).after(&category))?;
    tx.event(
        "expense_category.created",
        twb_core::serde_json::json!({"id": id, "name": category.name}),
    )?;
    Ok(category)
}

/// Changes the category with `apply`; the caller has parsed the sent keys.
pub fn update(
    tx: &Tx,
    id: i64,
    apply: impl FnOnce(&mut CategoryValues) -> Result<()>,
) -> Result<ExpenseCategory> {
    let old = get(tx, id)?;
    let mut values = CategoryValues {
        name: old.name.clone(),
        description: old.description.clone(),
        code: old.code.clone(),
        color: old.color.clone(),
        icon: old.icon.clone(),
        monthly_budget: old.monthly_budget,
        quarterly_budget: old.quarterly_budget,
        yearly_budget: old.yearly_budget,
        budget_threshold_percent: old.budget_threshold_percent,
        requires_receipt: old.requires_receipt,
        requires_approval: old.requires_approval,
        default_tax_rate: old.default_tax_rate,
        is_active: old.is_active,
        unit: old.unit.clone(),
        unit_price: old.unit_price,
    };
    apply(&mut values)?;
    check(tx, &values, Some(id))?;
    tx.execute(
        "UPDATE expense_categories SET name = ?1, description = ?2, code = ?3, color = ?4, icon = ?5,
             monthly_budget = ?6, quarterly_budget = ?7, yearly_budget = ?8, budget_threshold_percent = ?9,
             requires_receipt = ?10, requires_approval = ?11, default_tax_rate = ?12, is_active = ?13,
             unit = ?14, unit_price = ?15, updated_at = ?16 WHERE id = ?17",
        params![
            values.name.trim(),
            values.description,
            values.code,
            values.color,
            values.icon,
            values.monthly_budget,
            values.quarterly_budget,
            values.yearly_budget,
            values.budget_threshold_percent,
            values.requires_receipt,
            values.requires_approval,
            values.default_tax_rate,
            values.is_active,
            values.unit,
            values.unit_price,
            tx.now(),
            id
        ],
    )?;
    let category = with_utilizations(tx, get(tx, id)?)?;
    tx.log(
        Change::updated("expense_category", id, &category.name)
            .before(&old)
            .after(&category),
    )?;
    tx.event(
        "expense_category.updated",
        twb_core::serde_json::json!({"id": id, "name": category.name}),
    )?;
    Ok(category)
}

/// Deactivates a category (`delete_category`: the category is not deleted, it is switched off).
pub fn deactivate(tx: &Tx, id: i64) -> Result<ExpenseCategory> {
    let old = get(tx, id)?;
    tx.execute(
        "UPDATE expense_categories SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let category = with_utilizations(tx, get(tx, id)?)?;
    tx.log(
        Change::updated("expense_category", id, &category.name)
            .describe("Deactivated the expense category")
            .before(&old)
            .after(&category),
    )?;
    tx.event(
        "expense_category.updated",
        twb_core::serde_json::json!({"id": id, "name": category.name, "deactivated": true}),
    )?;
    Ok(category)
}
