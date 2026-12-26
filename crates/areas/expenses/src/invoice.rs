//! The expense side of bills: what an expense adds to a bill, which expenses a draft may bill,
//! the row a bill prints for an expense, and the lock of an issued invoice
//! (`app/services/invoice_costs_service.py`, `app/services/invoice_step_one_service.py`,
//! `app/routes/invoices.py`).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, params, params_from_iter};
use twb_core::{Date, Dec4, Error, Reader, Result, Tx, User};

use crate::rules;
use crate::store::{self, Expense, ExpenseValues};

/// The invoice that bills an expense when it was issued (not a draft, not cancelled).
#[derive(Debug, Clone, PartialEq)]
pub struct IssuedInvoice {
    pub id: i64,
    pub invoice_number: String,
}

pub fn issued_invoice(r: &Reader, expense: &Expense) -> Result<Option<IssuedInvoice>> {
    let Some(id) = expense.invoice_id else {
        return Ok(None);
    };
    let found: Option<(i64, String, Option<String>)> = r
        .query_row(
            "SELECT id, invoice_number, status FROM invoices WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(
        found.and_then(|(id, invoice_number, status)| match status.as_deref() {
            Some("draft") | Some("cancelled") => None,
            _ => Some(IssuedInvoice { id, invoice_number }),
        }),
    )
}

/// The old refusal text for an expense on an issued invoice.
pub fn lock_message(invoice_number: &str) -> String {
    format!(
        "This expense is on invoice {invoice_number}, which was issued: its amount, currency, date, \
         project and billable flag cannot change, and it cannot be deleted or rejected. Cancel the \
         invoice first."
    )
}

fn same_money(a: Dec4, b: Dec4) -> bool {
    matches!(
        (a.round_to(2), b.round_to(2)),
        (Ok(x), Ok(y)) if x == y
    )
}

/// The issued invoice that refuses this change, or `None`. `delete` is a deletion or a rejection.
pub fn edit_lock(
    r: &Reader,
    old: &Expense,
    new: &ExpenseValues,
    delete: bool,
) -> Result<Option<IssuedInvoice>> {
    let Some(invoice) = issued_invoice(r, old)? else {
        return Ok(None);
    };
    if delete {
        return Ok(Some(invoice));
    }
    let changed = !same_money(old.amount, new.amount)
        || !same_money(old.tax_amount, new.tax_amount)
        || old.expense_date != new.expense_date
        || old.project_id != new.project_id
        || old.billable != new.billable
        || !old
            .currency_code
            .trim()
            .eq_ignore_ascii_case(new.currency_code.trim());
    Ok(changed.then_some(invoice))
}

/// What an expense adds to an invoice: its amount with tax, to the cent (`expense_amount`).
pub fn expense_amount(expense: &Expense) -> Result<Dec4> {
    expense.total_amount.round_to(2)
}

/// What an invoice says about an expense: waiting for approval, was non-billable (`expense_statuses`).
pub fn expense_statuses(expense: &Expense) -> Vec<&'static str> {
    let mut statuses = Vec::new();
    if expense.status == rules::Status::Pending {
        statuses.push("pending");
    }
    if !expense.billable {
        statuses.push("non_billable");
    }
    statuses
}

/// Which expenses a draft may bill (`expenses_query`).
#[derive(Debug, Clone, Default)]
pub struct ExpenseQuery {
    pub project_ids: Vec<i64>,
    pub start: Option<Date>,
    pub end: Option<Date>,
    pub client_id: Option<i64>,
    pub client_entries: bool,
    pub invoice_id: Option<i64>,
    pub keep_own: bool,
}

pub fn expenses_query(r: &Reader, query: &ExpenseQuery) -> Result<Vec<Expense>> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<Sql> = Vec::new();
    let ids: Vec<i64> = query
        .project_ids
        .iter()
        .copied()
        .filter(|id| *id != 0)
        .collect();
    let mut scopes: Vec<String> = Vec::new();
    if !ids.is_empty() {
        let marks = vec!["?"; ids.len()].join(", ");
        scopes.push(format!("e.project_id IN ({marks})"));
        values.extend(ids.iter().map(|id| Sql::Integer(*id)));
    }
    if query.client_entries
        && let Some(cid) = query.client_id
    {
        scopes.push("(e.project_id IS NULL AND e.client_id = ?)".to_owned());
        values.push(Sql::Integer(cid));
    }
    if scopes.is_empty() {
        clauses.push("0=1".to_owned());
    } else {
        clauses.push(format!("({})", scopes.join(" OR ")));
    }
    clauses.push("e.status <> 'rejected'".to_owned());
    if let Some(start) = query.start {
        clauses.push("e.expense_date >= ?".to_owned());
        values.push(Sql::Text(start.to_string()));
    }
    if let Some(end) = query.end {
        clauses.push("e.expense_date <= ?".to_owned());
        values.push(Sql::Text(end.to_string()));
    }
    if let Some(invoice_id) = query.invoice_id {
        clauses.push("((e.invoice_id IS NULL AND (e.invoiced IS NULL OR e.invoiced = 0)) OR e.invoice_id = ?)".to_owned());
        values.push(Sql::Integer(invoice_id));
    } else {
        clauses
            .push("(e.invoice_id IS NULL AND (e.invoiced IS NULL OR e.invoiced = 0))".to_owned());
    }
    let mut clause = clauses.join(" AND ");
    if query.keep_own
        && let Some(invoice_id) = query.invoice_id
    {
        clause = format!("(({clause}) OR e.invoice_id = ?)");
        values.push(Sql::Integer(invoice_id));
    }
    let sql = format!(
        "SELECT {} FROM {} WHERE {clause} ORDER BY e.expense_date ASC, e.id ASC",
        store::SELECT,
        store::FROM
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params_from_iter(values), store::read_expense)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Marks an expense as invoiced on this invoice (`Expense.mark_as_invoiced`).
pub fn mark_as_invoiced(tx: &Tx, expense_id: i64, invoice_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE expenses SET invoiced = 1, invoice_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![invoice_id, tx.now(), expense_id],
    )?;
    Ok(())
}

/// Takes an expense off its invoice (`Expense.unmark_as_invoiced`).
pub fn unmark_as_invoiced(tx: &Tx, expense_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE expenses SET invoiced = 0, invoice_id = NULL, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), expense_id],
    )?;
    Ok(())
}

/// A new expense billed on a draft at once (`log_expense`). The caller marks it invoiced.
pub struct NewBilledExpense {
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub title: String,
    pub category: String,
    pub amount: Dec4,
    pub expense_date: Date,
    pub currency_code: String,
    pub notes: Option<String>,
    pub reimbursable: bool,
    pub receipt_path: Option<String>,
    pub approver_id: Option<i64>,
}

pub fn create_billed(tx: &Tx, new: NewBilledExpense) -> Result<Expense> {
    let title = new.title.trim().to_owned();
    if title.is_empty() {
        return Err(Error::field("title", "Title is required"));
    }
    let category = new.category.trim().to_owned();
    if category.is_empty() {
        return Err(Error::field("category", "Category is required"));
    }
    if new.amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be greater than zero"));
    }
    let values = ExpenseValues {
        title,
        description: None,
        category,
        amount: new.amount,
        currency_code: new.currency_code,
        tax_amount: Dec4::ZERO,
        tax_rate: Dec4::ZERO,
        quantity: None,
        unit: None,
        unit_price: None,
        payment_method: None,
        payment_date: None,
        billable: true,
        reimbursable: new.reimbursable,
        project_id: new.project_id,
        client_id: new.client_id,
        expense_date: new.expense_date,
        receipt_path: new.receipt_path,
        receipt_number: None,
        vendor: None,
        notes: rules::clean(new.notes),
        tags: Vec::new(),
    };
    let expense = store::create(tx, new.user_id, &values, values.receipt_path.clone())?;
    if let Some(approver_id) = new.approver_id {
        store::approve(tx, &expense, approver_id, None)
    } else {
        Ok(expense)
    }
}

/// The row step 1 of a draft lists for an expense (`_fill_expenses_and_costs`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct StepOneRow {
    pub id: i64,
    pub date: Date,
    pub title: String,
    pub category: String,
    pub person: String,
    pub project: Option<String>,
    pub amount: Dec4,
    pub currency: String,
    pub other_currency: bool,
    pub statuses: Vec<String>,
    pub checked: bool,
}

#[derive(Debug, Clone)]
pub struct StepOneChoice {
    pub query: ExpenseQuery,
    pub currency: String,
    pub changed: bool,
}

pub fn step_one_rows(r: &Reader, choice: &StepOneChoice) -> Result<Vec<StepOneRow>> {
    let draft = choice.query.invoice_id.is_some();
    let expenses = expenses_query(r, &choice.query)?;
    let mut rows = Vec::with_capacity(expenses.len());
    for expense in &expenses {
        let checked = (draft && expense.invoice_id == choice.query.invoice_id)
            || (choice.changed && expense.billable);
        rows.push(StepOneRow {
            id: expense.id,
            date: expense.expense_date,
            title: expense.title.clone(),
            category: expense.category.clone(),
            person: expense.user.clone().unwrap_or_default(),
            project: expense.project.clone(),
            amount: expense_amount(expense)?,
            currency: expense.currency_code.clone(),
            other_currency: !choice.currency.is_empty() && expense.currency_code != choice.currency,
            statuses: expense_statuses(expense)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            checked,
        });
    }
    Ok(rows)
}

/// The row the pdf area prints for an expense (`_normalize_expense_for_items_row`).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ItemsRow {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
}

pub fn items_row(expense: &Expense) -> Result<ItemsRow> {
    let mut description = expense.title.clone();
    if let Some(extra) = expense
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        description.push('\n');
        description.push_str(extra);
    }
    let amount = expense.total_amount;
    Ok(ItemsRow {
        description,
        quantity: Dec4::from_int(1)?,
        unit_price: amount,
        total_amount: amount,
    })
}

/// What the expenses and costs blocks of step 1 were shown for (`_expenses_costs_scope`).
pub fn costs_scope(
    start: Option<Date>,
    end: Option<Date>,
    project_ids: &[i64],
    client_entries: bool,
) -> String {
    let mut ids: Vec<i64> = project_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    format!(
        "{}|{}|{}|{}",
        start.map(|d| d.to_string()).unwrap_or_default(),
        end.map(|d| d.to_string()).unwrap_or_default(),
        ids.iter().map(i64::to_string).collect::<Vec<_>>().join(","),
        if client_entries { "1" } else { "" }
    )
}

/// Whether a person sees the project of an expense; an expense without a project belongs to its person
/// (`_expense_visible`).
pub fn expense_visible(r: &Reader, user: &User, expense: &Expense) -> Result<bool> {
    let scope = user.scope(r)?;
    if scope.projects.is_none() {
        return Ok(true);
    }
    Ok(match expense.project_id {
        Some(project_id) => scope.allows_project(project_id),
        None => expense.user_id == user.id,
    })
}

/// The old texts that say why a receipt was not saved (`_receipt_problems`).
pub fn receipt_error_text(problem: &str) -> &'static str {
    match problem {
        "no_file" => "Choose a file.",
        "file_type" => "Receipts and bills can be PNG, JPG, GIF or PDF files.",
        "file_name" => "The file name cannot be used; rename the file and try again.",
        "not_saved" => "The file could not be saved. Try again.",
        _ => "The receipt could not be saved.",
    }
}

/// The currency of a Harvest expense before it had a currency of its own (`_raw_expense_currency`):
/// the project's, else the client's, else the office default.
pub fn raw_expense_currency(
    project_currency: Option<&str>,
    client_currency: Option<&str>,
    default_currency: &str,
) -> String {
    let pick = |value: Option<&str>| -> Option<String> {
        let text = value?.trim().to_ascii_uppercase();
        if text.len() == 3 && text.chars().all(|c| c.is_ascii_alphabetic()) {
            Some(text)
        } else {
            None
        }
    };
    pick(project_currency)
        .or_else(|| pick(client_currency))
        .or_else(|| pick(Some(default_currency)))
        .unwrap_or_else(|| "EUR".to_owned())
}

/// Totals of one currency in the Harvest money report (`_add_expense_totals`).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ExpenseTotals {
    pub count: i64,
    pub total: Dec4,
}

pub fn add_expense_totals(
    groups: &mut BTreeMap<String, ExpenseTotals>,
    currency: &str,
    amount: Dec4,
) -> Result<()> {
    let bucket = groups.entry(currency.to_owned()).or_insert(ExpenseTotals {
        count: 0,
        total: Dec4::ZERO,
    });
    bucket.count += 1;
    bucket.total = bucket.total.add(amount)?;
    Ok(())
}

/// One row of the Harvest expense groups shown by the move-in page (`_expense_rows`).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ExpenseGroupRow {
    pub currency: String,
    pub count: i64,
    pub total: Dec4,
}

pub fn expense_rows(groups: &BTreeMap<String, ExpenseTotals>) -> Vec<ExpenseGroupRow> {
    groups
        .iter()
        .filter(|(_, bucket)| bucket.count != 0)
        .map(|(currency, bucket)| ExpenseGroupRow {
            currency: currency.clone(),
            count: bucket.count,
            total: bucket.total,
        })
        .collect()
}

/// The lines the Harvest command line prints for a group (`_print_expense_groups`).
pub fn expense_group_lines(label: &str, groups: &BTreeMap<String, ExpenseTotals>) -> Vec<String> {
    if groups.is_empty() {
        return vec![format!("{label}: none")];
    }
    groups
        .iter()
        .map(|(currency, bucket)| {
            format!("{label}: {currency}: count {}", bucket.count)
                + &format!(", total {}", format_amount(bucket.total))
        })
        .collect()
}

fn format_amount(amount: Dec4) -> String {
    let text = amount.to_string();
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
