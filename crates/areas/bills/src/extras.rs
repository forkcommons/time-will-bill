//! Costs, expenses, supplier bills and receipts, goods and the "Not logged yet" rows of a draft bill.

use std::collections::BTreeSet;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Dec4, Error, Reader, Result, Tx, User};

use crate::draft;
use crate::store::{self, Invoice};

/// The projects a draft bills: its own, those of its hours and those of its fees.
pub fn draft_projects(r: &Reader, inv: &Invoice) -> Result<Vec<i64>> {
    let mut ids = BTreeSet::new();
    if let Some(project) = inv.project_id {
        ids.insert(project);
    }
    for sql in [
        "SELECT DISTINCT t.project_id FROM time_entries t JOIN invoice_time_links l ON l.time_entry_id = t.id
         WHERE l.invoice_id = ?1 AND l.released_at IS NULL AND t.project_id IS NOT NULL",
        "SELECT DISTINCT project_id FROM project_fees WHERE invoice_id = ?1 AND project_id IS NOT NULL",
    ] {
        let mut q = r.prepare(sql)?;
        for row in q.query_map([inv.id], |x| x.get::<_, i64>(0))? {
            ids.insert(row?);
        }
    }
    Ok(ids.into_iter().collect())
}

/// Costs the period may be missing: a cost of the last bills before it that the period does not
/// have, and every asking recurring cost that falls in the period without a cost in it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct NotLoggedRow {
    pub key: String,
    pub description: String,
    pub category_id: Option<i64>,
    pub category: String,
    pub category_name: String,
    pub project_id: i64,
    pub last_amount: Dec4,
    pub last_date: Option<Date>,
    pub currency_code: String,
    pub recurring_cost_id: Option<i64>,
    pub ask_amount: bool,
}

fn category_key(cost: &twb_prices::projectcosts::ProjectCost) -> String {
    match cost.category_id {
        Some(id) => format!("id:{id}"),
        None => format!("legacy:{}", cost.category.trim().to_lowercase()),
    }
}

fn cost_key(cost: &twb_prices::projectcosts::ProjectCost) -> String {
    format!(
        "d|{}|{}|{}",
        cost.project_id,
        category_key(cost),
        cost.description.trim().to_lowercase()
    )
}

fn due_in_period(
    recurring: &twb_prices::recurring::RecurringCost,
    start: Date,
    end: Date,
) -> Option<Date> {
    let mut day = if recurring.ask_amount {
        recurring.start_date.unwrap_or(recurring.next_run_date)
    } else {
        recurring.next_run_date
    };
    if !twb_prices::recurring::frequency_ok(&recurring.frequency) {
        return None;
    }
    let anchor = recurring.start_date.unwrap_or(day);
    for _ in 0..10_000 {
        if day > end || recurring.end_date.is_some_and(|e| day > e) {
            return None;
        }
        if day >= start {
            return Some(day);
        }
        match twb_prices::recurring::next_run_date(
            &recurring.frequency,
            recurring.interval,
            day,
            anchor,
        ) {
            Ok(next) if next > day => day = next,
            _ => return None,
        }
    }
    None
}

fn recurring_over(recurring: &twb_prices::recurring::RecurringCost, start: Date) -> bool {
    !recurring.is_active || recurring.end_date.is_some_and(|e| e < start)
}

/// The "Not logged yet" rows of a draft (old `InvoiceCostsService.not_logged`).
pub fn not_logged(r: &Reader, inv: &Invoice) -> Result<Vec<NotLoggedRow>> {
    let (Some(start), Some(end)) = (inv.period_start, inv.period_end) else {
        return Ok(Vec::new());
    };
    let ids = draft_projects(r, inv)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut recurring_by_project = Vec::new();
    for pid in &ids {
        recurring_by_project.extend(twb_prices::recurring::list(r, *pid)?);
    }
    let mut present: BTreeSet<String> = BTreeSet::new();
    let mut cost_keys: Vec<(i64, String)> = Vec::new();
    for pid in &ids {
        let mut q = r.prepare(
            "SELECT id, recurring_cost_id FROM project_costs
             WHERE project_id = ?1 AND ((cost_date >= ?2 AND cost_date <= ?3) OR invoice_id = ?4)
             ORDER BY cost_date, id",
        )?;
        for row in q.query_map(params![pid, start, end, inv.id], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, Option<i64>>(1)?))
        })? {
            let (id, recurring) = row?;
            let cost = twb_prices::projectcosts::get(r, id)?;
            present.insert(cost_key(&cost));
            if let Some(recurring) = recurring {
                present.insert(format!("r|{recurring}"));
            }
            cost_keys.push((id, cost_key(&cost)));
        }
    }

    let mut rows: Vec<NotLoggedRow> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    let add = |rows: &mut Vec<NotLoggedRow>,
               seen: &mut BTreeSet<String>,
               key: String,
               cost: Option<&twb_prices::projectcosts::ProjectCost>,
               recurring: Option<&twb_prices::recurring::RecurringCost>| {
        if seen.contains(&key) {
            return;
        }
        seen.insert(key.clone());
        let description = cost
            .map(|c| c.description.clone())
            .or_else(|| recurring.map(|rc| rc.description.clone()))
            .unwrap_or_default();
        let category_id = cost
            .and_then(|c| c.category_id)
            .or_else(|| recurring.and_then(|rc| rc.category_id));
        let category = cost
            .map(|c| c.category.clone())
            .or_else(|| recurring.map(|rc| rc.category.clone()))
            .unwrap_or_default();
        let category_name = cost
            .map(|c| c.category_name.clone())
            .or_else(|| recurring.map(|rc| rc.category_name.clone()))
            .unwrap_or_default();
        let project_id = cost
            .map(|c| c.project_id)
            .or_else(|| recurring.map(|rc| rc.project_id))
            .unwrap_or_default();
        let last_amount = cost
            .map(|c| c.amount)
            .or_else(|| recurring.map(|rc| rc.amount))
            .unwrap_or(Dec4::ZERO);
        let last_date = cost.map(|c| c.cost_date);
        let currency_code = cost
            .map(|c| c.currency_code.clone())
            .or_else(|| recurring.map(|rc| rc.currency_code.clone()))
            .unwrap_or_default();
        rows.push(NotLoggedRow {
            key,
            description,
            category_id,
            category,
            category_name,
            project_id,
            last_amount,
            last_date,
            currency_code,
            recurring_cost_id: recurring.map(|rc| rc.id),
            ask_amount: recurring.is_some_and(|rc| rc.ask_amount),
        });
    };

    let mut counter = 0;
    for pid in &ids {
        let mut q = r.prepare(
            "SELECT i.id FROM invoices i JOIN project_costs c ON c.invoice_id = i.id
             WHERE c.project_id = ?1 AND i.status != 'cancelled' AND i.id != ?2
               AND coalesce(i.period_end, i.issue_date) < ?3
             GROUP BY i.id
             ORDER BY coalesce(i.period_end, i.issue_date) DESC, i.id DESC LIMIT 3",
        )?;
        let earlier: Vec<i64> = q
            .query_map(params![pid, inv.id, start], |x| x.get(0))?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        if earlier.is_empty() {
            continue;
        }
        let mut qc = r.prepare(
            "SELECT id FROM project_costs WHERE project_id = ?1
               AND invoice_id IN (SELECT value FROM json_each(?2))
             ORDER BY cost_date DESC, id DESC",
        )?;
        let earlier_json = twb_core::serde_json::to_string(&earlier)?;
        let earlier_costs: Vec<i64> = qc
            .query_map(params![pid, earlier_json], |x| x.get(0))?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        for cost_id in earlier_costs {
            let cost = twb_prices::projectcosts::get(r, cost_id)?;
            let dkey = cost_key(&cost);
            let rkey = cost.recurring_cost_id.map(|id| format!("r|{id}"));
            if present.contains(&dkey) || rkey.as_ref().is_some_and(|k| present.contains(k)) {
                continue;
            }
            let recurring = cost
                .recurring_cost_id
                .and_then(|id| recurring_by_project.iter().find(|rc| rc.id == id));
            if let Some(rec) = recurring
                && (recurring_over(rec, start) || due_in_period(rec, start, end).is_none())
            {
                continue;
            }
            let key = rkey.clone().unwrap_or_else(|| {
                counter += 1;
                format!("c{counter}")
            });
            add(&mut rows, &mut seen, key, Some(&cost), recurring);
        }
    }

    for rec in &recurring_by_project {
        if !rec.is_active || !rec.ask_amount {
            continue;
        }
        if rec.end_date.is_some_and(|e| e < start) {
            continue;
        }
        let key = format!("r|{}", rec.id);
        if present.contains(&key) || due_in_period(rec, start, end).is_none() {
            continue;
        }
        let last: Option<i64> = r
            .query_row(
                "SELECT id FROM project_costs WHERE recurring_cost_id = ?1
                 ORDER BY cost_date DESC, id DESC LIMIT 1",
                [rec.id],
                |x| x.get(0),
            )
            .optional()?;
        let cost = match last {
            Some(id) => Some(twb_prices::projectcosts::get(r, id)?),
            None => None,
        };
        let key = format!("r{}", rec.id);
        add(&mut rows, &mut seen, key, cost.as_ref(), Some(rec));
    }
    Ok(rows)
}

/// A cost logged on a draft: in the draft's money, billable, dated inside its period.
pub struct NewCost {
    pub project_id: i64,
    pub description: String,
    pub category_id: Option<i64>,
    pub category: Option<String>,
    pub amount: Dec4,
    pub cost_date: Date,
    pub notes: Option<String>,
    /// `once`, `monthly` (same amount every month) or `monthly_ask` (asks each period).
    pub repeat: String,
    pub recurring_cost_id: Option<i64>,
    pub receipt_path: Option<String>,
}

fn in_period(inv: &Invoice, day: Date, field: &str) -> Result<()> {
    if let Some(start) = inv.period_start
        && day < start
    {
        return Err(
            Error::field(field, "This date is before the invoice's period.")
                .with("code_detail", "date_outside_period"),
        );
    }
    if let Some(end) = inv.period_end
        && day > end
    {
        return Err(
            Error::field(field, "This date is after the invoice's period.")
                .with("code_detail", "date_outside_period"),
        );
    }
    Ok(())
}

/// The projects a cost may go on: the draft's. An unknown project falls back to the bill's own.
fn cost_project(r: &Reader, inv: &Invoice, asked: Option<i64>) -> Result<i64> {
    let projects = draft_projects(r, inv)?;
    if projects.is_empty() {
        return Err(Error::field("project_id", "Project costs need a project.")
            .with("code_detail", "no_project"));
    }
    match asked {
        Some(pid) if projects.contains(&pid) => Ok(pid),
        _ => inv
            .project_id
            .or_else(|| projects.first().copied())
            .ok_or_else(|| {
                Error::field("project_id", "Project costs need a project.")
                    .with("code_detail", "no_project")
            }),
    }
}

#[allow(clippy::too_many_arguments)]
fn recurring_body(
    description: &str,
    category_id: Option<i64>,
    category: Option<&str>,
    category_name: &str,
    amount: Dec4,
    next_run_date: Date,
    start_date: Date,
    currency_code: &str,
    ask_amount: bool,
) -> twb_core::serde_json::Value {
    let mut body = twb_core::serde_json::json!({
        "description": description,
        "amount": amount.to_string(),
        "frequency": "monthly",
        "interval": 1,
        "next_run_date": next_run_date.to_string(),
        "start_date": start_date.to_string(),
        "currency_code": currency_code,
        "billable": true,
        "is_active": true,
        "ask_amount": ask_amount,
    });
    if let Some(id) = category_id {
        body["category_id"] = twb_core::serde_json::json!(id);
    }
    if let Some(text) = category {
        body["category"] = twb_core::serde_json::json!(text);
    }
    if category_id.is_none() && category.is_none() && !category_name.is_empty() {
        body["category"] = twb_core::serde_json::json!(category_name);
    }
    body
}

/// Logs a cost on the draft and puts it on a cost line (old `log_cost`).
pub fn log_cost(tx: &Tx, user: &User, id: i64, new: &NewCost) -> Result<Invoice> {
    let inv = store::get(tx, id)?;
    store::require_draft(&inv)?;
    let project_id = cost_project(tx, &inv, Some(new.project_id))?;
    let description = new.description.trim();
    if description.is_empty() {
        return Err(Error::field("description", "This field is required."));
    }
    if new.category_id.is_none()
        && new
            .category
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        return Err(Error::field("category", "This field is required."));
    }
    in_period(&inv, new.cost_date, "cost_date")?;
    let repeat = new.repeat.as_str();
    let repeat_monthly = repeat == "monthly" || repeat == "monthly_ask";
    let projects = draft_projects(tx, &inv)?;
    let input = twb_prices::projectcosts::CostInput {
        description: Some(description.chars().take(500).collect()),
        category_id: new.category_id,
        category: new.category.clone(),
        amount: Some(twb_core::serde_json::Value::String(new.amount.to_string())),
        cost_date: Some(new.cost_date.to_string()),
        billable: Some(true),
        notes: new.notes.clone(),
        currency_code: Some(inv.currency_code.clone()),
    };
    let mut recurring_id = new.recurring_cost_id;
    if repeat_monthly {
        let next =
            twb_prices::recurring::next_run_date("monthly", 1, new.cost_date, new.cost_date)?;
        let body = recurring_body(
            description,
            new.category_id,
            new.category.as_deref(),
            "",
            new.amount,
            next,
            new.cost_date,
            &inv.currency_code,
            repeat == "monthly_ask",
        );
        let recurring = twb_prices::recurring::create(tx, user, project_id, &body)?;
        recurring_id = Some(recurring.id);
    }
    let cost = twb_prices::costlines::log_cost(
        tx,
        id,
        &projects,
        project_id,
        user.id,
        &input,
        recurring_id,
    )?;
    if let Some(path) = &new.receipt_path {
        twb_prices::projectcosts::set_receipt_path(tx, cost.id, Some(path))?;
    }
    if let Some(rec) = recurring_id
        && new.recurring_cost_id.is_some()
    {
        twb_prices::recurring::after_logged(
            tx,
            rec,
            Some(new.amount),
            inv.period_end.unwrap_or(new.cost_date),
        )?;
    }
    draft::add_costs(tx, user, id, &[cost.id], None)
}

/// The row a "Not logged yet" form names, found among the rows the period still misses.
fn missing_row(
    r: &Reader,
    inv: &Invoice,
    recurring_cost_id: Option<i64>,
    category_id: Option<i64>,
    category: Option<&str>,
    description: &str,
) -> Result<NotLoggedRow> {
    let rows = not_logged(r, inv)?;
    let found = rows.into_iter().find(|row| {
        if let Some(rid) = recurring_cost_id {
            return row.recurring_cost_id == Some(rid);
        }
        if row.recurring_cost_id.is_some() {
            return false;
        }
        if row.description.trim().to_lowercase() != description.trim().to_lowercase() {
            return false;
        }
        if category_id.is_some() || row.category_id.is_some() {
            return row.category_id == category_id;
        }
        row.category.trim().to_lowercase() == category.unwrap_or("").trim().to_lowercase()
    });
    found.ok_or_else(|| {
        Error::conflict("This cost is already logged for this period.")
            .with("code_detail", "already_logged")
    })
}

/// `+` on a Not logged yet row: the cost is logged on the period's last day and billed on the draft.
pub struct MissingCost {
    pub project_id: Option<i64>,
    pub description: String,
    pub category_id: Option<i64>,
    pub category: Option<String>,
    pub recurring_cost_id: Option<i64>,
    pub amount: Dec4,
    pub receipt_path: Option<String>,
}

pub fn log_missing_cost(tx: &Tx, user: &User, id: i64, new: &MissingCost) -> Result<Invoice> {
    let inv = store::get(tx, id)?;
    store::require_draft(&inv)?;
    let Some(period_end) = inv.period_end else {
        return Err(Error::conflict("This invoice has no period.").with("code_detail", "no_period"));
    };
    let row = missing_row(
        tx,
        &inv,
        new.recurring_cost_id,
        new.category_id,
        new.category.as_deref(),
        &new.description,
    )?;
    let project_id = new
        .project_id
        .filter(|p| {
            draft_projects(tx, &inv)
                .map(|ids| ids.contains(p))
                .unwrap_or(false)
        })
        .unwrap_or(row.project_id);
    log_cost(
        tx,
        user,
        id,
        &NewCost {
            project_id,
            description: row.description.clone(),
            category_id: row.category_id,
            category: Some(row.category.clone()),
            amount: new.amount,
            cost_date: period_end,
            notes: None,
            repeat: "once".into(),
            recurring_cost_id: row.recurring_cost_id,
            receipt_path: new.receipt_path.clone(),
        },
    )
}

fn active_recurring_like(
    r: &Reader,
    project_id: i64,
    category_id: Option<i64>,
    category: Option<&str>,
    description: &str,
) -> Result<bool> {
    let wanted = description.trim().to_lowercase();
    for rec in twb_prices::recurring::list(r, project_id)? {
        if !rec.is_active || rec.description.trim().to_lowercase() != wanted {
            continue;
        }
        let same_category = if category_id.is_some() || rec.category_id.is_some() {
            rec.category_id == category_id
        } else {
            rec.category.trim().to_lowercase() == category.unwrap_or("").trim().to_lowercase()
        };
        if same_category {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Make it recurring: a Not logged yet row becomes a monthly recurring cost from the next period.
pub fn make_cost_recurring(tx: &Tx, user: &User, id: i64, new: &MissingCost) -> Result<()> {
    let inv = store::get(tx, id)?;
    store::require_draft(&inv)?;
    let Some(period_end) = inv.period_end else {
        return Err(Error::conflict("This invoice has no period.").with("code_detail", "no_period"));
    };
    let row = missing_row(
        tx,
        &inv,
        new.recurring_cost_id,
        new.category_id,
        new.category.as_deref(),
        &new.description,
    )?;
    if row.description.trim().is_empty() {
        return Err(Error::field("description", "This field is required."));
    }
    if new.recurring_cost_id.is_some()
        || active_recurring_like(
            tx,
            row.project_id,
            row.category_id,
            Some(&row.category),
            &row.description,
        )?
    {
        return Err(Error::conflict("This cost already repeats every month.")
            .with("code_detail", "already_recurring"));
    }
    let next = twb_prices::recurring::next_run_date("monthly", 1, period_end, period_end)?;
    let body = recurring_body(
        &row.description,
        row.category_id,
        Some(&row.category),
        &row.category_name,
        new.amount,
        next,
        next,
        &inv.currency_code,
        false,
    );
    twb_prices::recurring::create(tx, user, row.project_id, &body)?;
    Ok(())
}

/// A new expense billed on the draft at once.
pub struct NewExpense {
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub title: String,
    pub category: String,
    pub amount: Dec4,
    pub expense_date: Date,
    pub notes: Option<String>,
    pub reimbursable: bool,
    pub receipt_path: Option<String>,
    pub approver_id: Option<i64>,
}

pub fn log_expense(tx: &Tx, id: i64, new: &NewExpense) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    store::require_draft(&before)?;
    let title = new.title.trim();
    if title.is_empty() {
        return Err(Error::field("title", "This field is required."));
    }
    let category = new.category.trim();
    if category.is_empty() {
        return Err(Error::field("category", "This field is required."));
    }
    if new.amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be positive"));
    }
    in_period(&before, new.expense_date, "expense_date")?;
    let projects = draft_projects(tx, &before)?;
    let project_id = new
        .project_id
        .filter(|p| projects.contains(p))
        .or(before.project_id);
    let expense = twb_expenses::invoice::create_billed(
        tx,
        twb_expenses::invoice::NewBilledExpense {
            user_id: new.user_id,
            project_id,
            client_id: Some(before.client_id),
            title: title.chars().take(200).collect(),
            category: category.chars().take(50).collect(),
            amount: new.amount,
            expense_date: new.expense_date,
            currency_code: before.currency_code.clone(),
            notes: new.notes.clone(),
            reimbursable: new.reimbursable,
            receipt_path: new.receipt_path.clone(),
            approver_id: new.approver_id,
        },
    )?;
    twb_expenses::invoice::mark_as_invoiced(tx, expense.id, id)?;
    draft::recalculated(tx, id, &before, "Expense logged")
}

/// Approves a pending expense from the bill page.
pub fn approve_expense(tx: &Tx, user: &User, expense_id: i64, notes: Option<&str>) -> Result<()> {
    if !(user.is_admin || user.can_any(&["view_all_time_entries", "approve_expenses"])) {
        return Err(Error::forbidden());
    }
    let expense = twb_expenses::store::get(tx, expense_id)?;
    if !twb_expenses::invoice::expense_visible(tx, user, &expense)? {
        return Err(Error::forbidden());
    }
    if expense.status != twb_expenses::rules::Status::Pending {
        return Err(Error::conflict("Only pending expenses can be approved.")
            .with("code_detail", "invalid_status"));
    }
    twb_expenses::store::approve(tx, &expense, user.id, notes)?;
    Ok(())
}

/// Links costs of the draft without a line to the line that bills them.
pub fn link_costs(tx: &Tx, id: i64, pairs: &[(i64, i64)]) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    store::require_draft(&before)?;
    if pairs.is_empty() {
        return Err(Error::field("links", "Pick the line that bills each cost."));
    }
    for &(cost_id, line_id) in pairs {
        let cost = twb_prices::projectcosts::get(tx, cost_id)?;
        if cost.invoice_id != Some(id) || cost.invoice_item_id.is_some() {
            return Err(Error::conflict("This cost is not on this invoice.")
                .with("code_detail", "cost_not_on_invoice"));
        }
        let item = store::item(tx, id, line_id)?;
        if !matches!(item.kind.as_str(), "manual" | "cost") {
            return Err(Error::field("line", "unknown"));
        }
    }
    twb_prices::costlines::link(tx, id, pairs)?;
    for &(_, line_id) in pairs {
        let mut item = store::item(tx, id, line_id)?;
        item.kind = "cost".into();
        item.price_edited = true;
        item.description_edited = true;
        store::save_item(tx, &item, before.decimals())?;
    }
    draft::recalculated(tx, id, &before, "Costs linked to their lines")
}

/// Changes a good of the draft; only what is sent changes.
pub fn update_good(
    tx: &Tx,
    id: i64,
    good: i64,
    input: &twb_prices::goods::GoodInput,
) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    store::require_draft(&before)?;
    let old = twb_prices::goods::get(tx, good)?;
    if old.invoice_id != Some(id) {
        return Err(Error::not_found("Good not found."));
    }
    twb_prices::goods::update(tx, good, input)?;
    draft::recalculated(tx, id, &before, "Good saved")
}
