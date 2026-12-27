//! Reading and writing `expenses`, and the queries of the lists, the dashboard and the reports.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::rusqlite::{OptionalExtension, Row, params, params_from_iter};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, files, list,
};

use crate::categories::{self, ExpenseCategory};
use crate::rules::{self, Status};

/// A receipt upload: images and PDF, up to 10 MB.
pub const RECEIPT_RULES: files::Rules = files::Rules {
    max_bytes: 10 * 1024 * 1024,
    extensions: &["png", "jpg", "jpeg", "gif", "pdf"],
};

/// Stores a receipt with core files. A bad file names the form field `receipt_file`.
pub async fn save_receipt(files: &files::Files, name: &str, bytes: &[u8]) -> Result<files::Stored> {
    files
        .save("receipts", name, bytes, RECEIPT_RULES)
        .await
        .map_err(|e| {
            if let Some(message) = e.fields.get("file") {
                Error::field("receipt_file", message.clone())
            } else {
                e
            }
        })
}

/// One row of `expenses`, as old `Expense.to_dict`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Expense {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub category: String,
    pub amount: Dec4,
    pub currency_code: String,
    pub tax_amount: Dec4,
    pub tax_rate: Dec4,
    pub total_amount: Dec4,
    /// The quantity of a unit-priced category, and the unit and price of this expense at the moment
    /// it was entered.
    pub quantity: Option<Dec4>,
    pub unit: Option<String>,
    pub unit_price: Option<Dec4>,
    pub payment_method: Option<String>,
    pub payment_date: Option<Date>,
    pub status: Status,
    pub approved_by: Option<i64>,
    pub approved_at: Option<Instant>,
    pub rejection_reason: Option<String>,
    pub billable: bool,
    pub reimbursable: bool,
    pub invoiced: bool,
    pub invoice_id: Option<i64>,
    pub reimbursed: bool,
    pub reimbursed_at: Option<Instant>,
    pub expense_date: Date,
    pub receipt_path: Option<String>,
    pub receipt_number: Option<String>,
    pub vendor: Option<String>,
    pub notes: Option<String>,
    pub tags: Vec<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user: Option<String>,
    pub project: Option<String>,
    pub client: Option<String>,
    pub approver: Option<String>,
}

/// The editable values of an expense.
#[derive(Debug, Clone)]
pub struct ExpenseValues {
    pub title: String,
    pub description: Option<String>,
    pub category: String,
    pub amount: Dec4,
    pub currency_code: String,
    pub tax_amount: Dec4,
    pub tax_rate: Dec4,
    pub quantity: Option<Dec4>,
    pub unit: Option<String>,
    pub unit_price: Option<Dec4>,
    pub payment_method: Option<String>,
    pub payment_date: Option<Date>,
    pub billable: bool,
    pub reimbursable: bool,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub expense_date: Date,
    pub receipt_path: Option<String>,
    pub receipt_number: Option<String>,
    pub vendor: Option<String>,
    pub notes: Option<String>,
    pub tags: Vec<String>,
}

impl ExpenseValues {
    pub fn from_expense(e: &Expense) -> ExpenseValues {
        ExpenseValues {
            title: e.title.clone(),
            description: e.description.clone(),
            category: e.category.clone(),
            amount: e.amount,
            currency_code: e.currency_code.clone(),
            tax_amount: e.tax_amount,
            tax_rate: e.tax_rate,
            quantity: e.quantity,
            unit: e.unit.clone(),
            unit_price: e.unit_price,
            payment_method: e.payment_method.clone(),
            payment_date: e.payment_date,
            billable: e.billable,
            reimbursable: e.reimbursable,
            project_id: e.project_id,
            client_id: e.client_id,
            expense_date: e.expense_date,
            receipt_path: e.receipt_path.clone(),
            receipt_number: e.receipt_number.clone(),
            vendor: e.vendor.clone(),
            notes: e.notes.clone(),
            tags: e.tags.clone(),
        }
    }
}

pub(crate) const SELECT: &str =
    "e.id, e.user_id, e.project_id, e.client_id, e.title, e.description, e.category,
    e.amount, e.currency_code, coalesce(e.tax_amount, 0), coalesce(e.tax_rate, 0),
    e.payment_method, e.payment_date, e.status, e.approved_by, e.approved_at, e.rejection_reason,
    e.billable, e.reimbursable, e.invoiced, e.invoice_id, e.reimbursed, e.reimbursed_at,
    e.expense_date, e.receipt_path, e.receipt_number, e.vendor, e.notes, e.tags,
    e.created_at, e.updated_at, u.username, p.name, c.name, a.username,
    e.quantity, e.unit, e.unit_price";

pub(crate) const FROM: &str = "expenses e
    LEFT JOIN users u ON u.id = e.user_id
    LEFT JOIN projects p ON p.id = e.project_id
    LEFT JOIN clients c ON c.id = e.client_id
    LEFT JOIN users a ON a.id = e.approved_by";

pub(crate) fn read_expense(row: &Row) -> twb_core::rusqlite::Result<Expense> {
    let amount: Dec4 = row.get(7)?;
    let tax_amount: Dec4 = row.get(9)?;
    let total_amount = rules::total_amount(amount, tax_amount)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let tags: Option<String> = row.get(28)?;
    Ok(Expense {
        id: row.get(0)?,
        user_id: row.get(1)?,
        project_id: row.get(2)?,
        client_id: row.get(3)?,
        title: row.get(4)?,
        description: row.get(5)?,
        category: row.get(6)?,
        amount,
        currency_code: row.get(8)?,
        tax_amount,
        tax_rate: row.get(10)?,
        total_amount,
        quantity: row.get(35)?,
        unit: row.get(36)?,
        unit_price: row.get(37)?,
        payment_method: row.get(11)?,
        payment_date: row.get(12)?,
        status: row.get(13)?,
        approved_by: row.get(14)?,
        approved_at: row.get(15)?,
        rejection_reason: row.get(16)?,
        billable: row.get(17)?,
        reimbursable: row.get(18)?,
        invoiced: row.get(19)?,
        invoice_id: row.get(20)?,
        reimbursed: row.get(21)?,
        reimbursed_at: row.get(22)?,
        expense_date: row.get(23)?,
        receipt_path: row.get(24)?,
        receipt_number: row.get(25)?,
        vendor: row.get(26)?,
        notes: row.get(27)?,
        tags: rules::tag_list(tags.as_deref()),
        created_at: row.get(29)?,
        updated_at: row.get(30)?,
        user: row.get(31)?,
        project: row.get(32)?,
        client: row.get(33)?,
        approver: row.get(34)?,
    })
}

fn missing() -> Error {
    Error::not_found("Expense not found")
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Expense>> {
    Ok(r.query_row(
        &format!("SELECT {SELECT} FROM {FROM} WHERE e.id = ?1"),
        [id],
        read_expense,
    )
    .optional()?)
}

/// Stores or clears the receipt file of an expense.
pub fn set_receipt_path(tx: &Tx, id: i64, path: Option<&str>) -> Result<()> {
    tx.execute(
        "UPDATE expenses SET receipt_path = ?1, updated_at = ?2 WHERE id = ?3",
        params![path, tx.now(), id],
    )?;
    Ok(())
}

pub fn get(r: &Reader, id: i64) -> Result<Expense> {
    find(r, id)?.ok_or_else(missing)
}

/// Whether a person can see and open this expense: its own, one they approved, any for an
/// administrator who sees prices, and a pending one for an approver. A person without `see_prices`
/// sees only their own rows and the rows they may approve.
pub fn visible_to(user: &User, expense: &Expense) -> bool {
    (user.is_admin && user.see_prices())
        || expense.user_id == user.id
        || expense.approved_by == Some(user.id)
        || (expense.status == Status::Pending
            && user.can_any(&["view_all_time_entries", "approve_expenses"]))
}

/// Whether a person may change or delete this expense: its own or any for an administrator.
pub fn editable_by(user: &User, expense: &Expense) -> bool {
    user.is_admin || expense.user_id == user.id
}

fn bool_to_int(value: bool) -> i64 {
    if value { 1 } else { 0 }
}

/// The conditions of a list, a sum or an export. `own_or_approved` is for a person who sees the
/// own expenses and those they approved.
#[derive(Debug, Clone, Default)]
pub struct ExpenseFilter {
    pub own_or_approved: Option<i64>,
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub status: Option<Status>,
    pub category: Option<String>,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub billable: Option<bool>,
    pub reimbursable: Option<bool>,
}

impl ExpenseFilter {
    /// The conditions for the sum and the other queries that are not the list.
    pub fn where_sql(&self, q: Option<&str>) -> (String, Vec<Sql>) {
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Sql> = Vec::new();
        if let Some(uid) = self.own_or_approved {
            clauses.push(format!("(e.user_id = {uid} OR e.approved_by = {uid})"));
        }
        if let Some(uid) = self.user_id {
            clauses.push("e.user_id = ?".to_owned());
            values.push(Sql::Integer(uid));
        }
        if let Some(pid) = self.project_id {
            clauses.push("e.project_id = ?".to_owned());
            values.push(Sql::Integer(pid));
        }
        if let Some(cid) = self.client_id {
            clauses.push("e.client_id = ?".to_owned());
            values.push(Sql::Integer(cid));
        }
        if let Some(status) = self.status {
            clauses.push("e.status = ?".to_owned());
            values.push(Sql::Text(status.as_str().to_owned()));
        }
        if let Some(category) = &self.category {
            clauses.push("e.category = ?".to_owned());
            values.push(Sql::Text(category.clone()));
        }
        if let Some(start) = self.start_date {
            clauses.push("e.expense_date >= ?".to_owned());
            values.push(Sql::Text(start.to_string()));
        }
        if let Some(end) = self.end_date {
            clauses.push("e.expense_date <= ?".to_owned());
            values.push(Sql::Text(end.to_string()));
        }
        if let Some(billable) = self.billable {
            clauses.push("e.billable = ?".to_owned());
            values.push(Sql::Integer(bool_to_int(billable)));
        }
        if let Some(reimbursable) = self.reimbursable {
            clauses.push("e.reimbursable = ?".to_owned());
            values.push(Sql::Integer(bool_to_int(reimbursable)));
        }
        if let Some(q) = q.map(str::trim).filter(|q| !q.is_empty()) {
            let like = format!(
                "%{}%",
                q.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            clauses.push(
                "(twb_lower(e.title) LIKE twb_lower(?) ESCAPE '\\'
                  OR twb_lower(coalesce(e.description, '')) LIKE twb_lower(?) ESCAPE '\\'
                  OR twb_lower(coalesce(e.vendor, '')) LIKE twb_lower(?) ESCAPE '\\'
                  OR twb_lower(coalesce(e.notes, '')) LIKE twb_lower(?) ESCAPE '\\')"
                    .to_owned(),
            );
            for _ in 0..4 {
                values.push(Sql::Text(like.clone()));
            }
        }
        let sql = if clauses.is_empty() {
            "1=1".to_owned()
        } else {
            clauses.join(" AND ")
        };
        (sql, values)
    }

    fn core_filter(&self) -> Filter {
        let mut filter = Filter::new();
        if let Some(uid) = self.own_or_approved {
            filter.and(format!("(e.user_id = {uid} OR e.approved_by = {uid})"));
        }
        if let Some(uid) = self.user_id {
            filter.bind("e.user_id = ?", uid);
        }
        if let Some(pid) = self.project_id {
            filter.bind("e.project_id = ?", pid);
        }
        if let Some(cid) = self.client_id {
            filter.bind("e.client_id = ?", cid);
        }
        if let Some(status) = self.status {
            filter.bind("e.status = ?", status.as_str().to_owned());
        }
        if let Some(category) = &self.category {
            filter.bind("e.category = ?", category.clone());
        }
        if let Some(start) = self.start_date {
            filter.bind("e.expense_date >= ?", start.to_string());
        }
        if let Some(end) = self.end_date {
            filter.bind("e.expense_date <= ?", end.to_string());
        }
        if let Some(billable) = self.billable {
            filter.bind("e.billable = ?", bool_to_int(billable));
        }
        if let Some(reimbursable) = self.reimbursable {
            filter.bind("e.reimbursable = ?", bool_to_int(reimbursable));
        }
        filter
    }
}

const SPEC: ListSpec = ListSpec {
    select: SELECT,
    from: FROM,
    sort: &[
        ("expense_date", "e.expense_date"),
        ("title", "e.title"),
        ("category", "e.category"),
        ("status", "e.status"),
        ("created_at", "e.created_at"),
        ("updated_at", "e.updated_at"),
    ],
    price_sort: &[
        ("amount", "e.amount"),
        ("tax_amount", "e.tax_amount"),
        ("total_amount", "e.amount + coalesce(e.tax_amount, 0)"),
    ],
    default_sort: "-expense_date",
    search: &["e.title", "e.description", "e.vendor", "e.notes"],
    ..ListSpec::DEFAULT
};

/// One page of expenses. A member sorts by a price only with `see_prices`.
pub fn page(
    r: &Reader,
    user: &User,
    filter: &ExpenseFilter,
    query: &ListQuery,
) -> Result<Page<Expense>> {
    list(r, user, &SPEC, query, filter.core_filter(), read_expense)
}

/// All expenses that fit the filter, newest first, for the export.
pub fn all(r: &Reader, filter: &ExpenseFilter, q: Option<&str>) -> Result<Vec<Expense>> {
    let (where_sql, values) = filter.where_sql(q);
    let sql = format!(
        "SELECT {SELECT} FROM {FROM} WHERE {where_sql} ORDER BY e.expense_date DESC, e.id DESC"
    );
    let mut statement = r.prepare(&sql)?;
    let rows = statement.query_map(params_from_iter(values), read_expense)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The total with tax of the expenses that fit the filter.
pub fn total_amount(r: &Reader, filter: &ExpenseFilter, q: Option<&str>) -> Result<Dec4> {
    let (where_sql, values) = filter.where_sql(q);
    let sql = format!(
        "SELECT coalesce(sum(e.amount + coalesce(e.tax_amount, 0)), 0) FROM expenses e WHERE {where_sql}"
    );
    Ok(r.query_row(&sql, params_from_iter(values), |row| row.get(0))?)
}

fn exists(r: &Reader, table: &'static str, id: i64) -> Result<bool> {
    Ok(r.query_row(
        &format!("SELECT count(*) > 0 FROM {table} WHERE id = ?1"),
        [id],
        |row| row.get(0),
    )?)
}

/// The rules a new or changed expense must follow.
pub fn check_values(r: &Reader, values: &ExpenseValues) -> Result<()> {
    if values.title.trim().is_empty() {
        return Err(Error::field("title", "Title is required"));
    }
    if values.title.chars().count() > 200 {
        return Err(Error::field(
            "title",
            "The title is too long. Use 200 characters at most.",
        ));
    }
    if values.category.trim().is_empty() {
        return Err(Error::field("category", "Category is required"));
    }
    if values.amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be greater than zero"));
    }
    if let Some(pid) = values.project_id
        && !exists(r, "projects", pid)?
    {
        return Err(Error::field("project_id", "Invalid project"));
    }
    if let Some(cid) = values.client_id
        && !exists(r, "clients", cid)?
    {
        return Err(Error::field("client_id", "Invalid client"));
    }
    Ok(())
}

pub fn create(
    tx: &Tx,
    user_id: i64,
    values: &ExpenseValues,
    receipt_path: Option<String>,
) -> Result<Expense> {
    check_values(tx, values)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO expenses (user_id, project_id, client_id, title, description, category, amount,
             currency_code, tax_amount, tax_rate, quantity, unit, unit_price, payment_method, payment_date,
             status, billable, reimbursable, expense_date, receipt_path, receipt_number, vendor, notes, tags,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 'pending', ?16, ?17,
             ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?24)",
        params![
            user_id,
            values.project_id,
            values.client_id,
            values.title.trim(),
            values.description,
            values.category.trim(),
            values.amount,
            values.currency_code,
            values.tax_amount,
            values.tax_rate,
            values.quantity,
            values.unit,
            values.unit_price,
            values.payment_method,
            values.payment_date,
            values.billable,
            values.reimbursable,
            values.expense_date,
            receipt_path,
            values.receipt_number,
            values.vendor,
            values.notes,
            rules::join_tags(&values.tags),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let expense = get(tx, id)?;
    tx.log(Change::created("expense", id, &expense.title).after(&expense))?;
    tx.event_for(
        "expense.created",
        twb_core::serde_json::json!({"id": id, "user_id": user_id}),
        &Audience::new()
            .user(user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

pub fn update(tx: &Tx, old: &Expense, values: &ExpenseValues) -> Result<Expense> {
    check_values(tx, values)?;
    tx.execute(
        "UPDATE expenses SET title = ?1, description = ?2, category = ?3, amount = ?4,
             currency_code = ?5, tax_amount = ?6, tax_rate = ?7, payment_method = ?8,
             payment_date = ?9, billable = ?10, reimbursable = ?11, project_id = ?12, client_id = ?13,
             expense_date = ?14, receipt_path = ?15, receipt_number = ?16, vendor = ?17, notes = ?18,
             tags = ?19, quantity = ?20, unit = ?21, unit_price = ?22, updated_at = ?23
         WHERE id = ?24",
        params![
            values.title.trim(),
            values.description,
            values.category.trim(),
            values.amount,
            values.currency_code,
            values.tax_amount,
            values.tax_rate,
            values.payment_method,
            values.payment_date,
            values.billable,
            values.reimbursable,
            values.project_id,
            values.client_id,
            values.expense_date,
            values.receipt_path,
            values.receipt_number,
            values.vendor,
            values.notes,
            rules::join_tags(&values.tags),
            values.quantity,
            values.unit,
            values.unit_price,
            tx.now(),
            old.id
        ],
    )?;
    let expense = get(tx, old.id)?;
    tx.log(
        Change::updated("expense", old.id, &expense.title)
            .before(old)
            .after(&expense),
    )?;
    tx.event_for(
        "expense.updated",
        twb_core::serde_json::json!({"id": old.id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

/// Approves a pending expense, with the old note format. `notes` is the approval note.
pub fn approve(tx: &Tx, old: &Expense, approver_id: i64, notes: Option<&str>) -> Result<Expense> {
    if old.status != Status::Pending {
        return Err(Error::invalid("Only pending expenses can be approved"));
    }
    let now = tx.now();
    let notes = rules::clean(notes.map(str::to_owned));
    let new_notes = match notes {
        Some(note) => Some(format!(
            "{}\n\nApproval notes: {note}",
            old.notes.clone().unwrap_or_default()
        )),
        None => old.notes.clone(),
    };
    tx.execute(
        "UPDATE expenses SET status = 'approved', approved_by = ?1, approved_at = ?2, notes = ?3,
             updated_at = ?2 WHERE id = ?4",
        params![approver_id, now, new_notes, old.id],
    )?;
    let expense = get(tx, old.id)?;
    tx.log(
        Change::updated("expense", old.id, &expense.title)
            .before(old)
            .after(&expense),
    )?;
    tx.event_for(
        "expense.approved",
        twb_core::serde_json::json!({"id": old.id, "approved_by": approver_id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

pub fn reject(tx: &Tx, old: &Expense, rejecter_id: i64, reason: &str) -> Result<Expense> {
    if old.status != Status::Pending {
        return Err(Error::invalid("Only pending expenses can be rejected"));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field("reason", "reason is required"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE expenses SET status = 'rejected', approved_by = ?1, approved_at = ?2,
             rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![rejecter_id, now, reason, old.id],
    )?;
    let expense = get(tx, old.id)?;
    tx.log(
        Change::updated("expense", old.id, &expense.title)
            .before(old)
            .after(&expense),
    )?;
    tx.event_for(
        "expense.rejected",
        twb_core::serde_json::json!({"id": old.id, "rejected_by": rejecter_id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

pub fn reimburse(tx: &Tx, old: &Expense) -> Result<Expense> {
    if old.status != Status::Approved {
        return Err(Error::invalid(
            "Only approved expenses can be marked as reimbursed",
        ));
    }
    if !old.reimbursable {
        return Err(Error::invalid("This expense is not marked as reimbursable"));
    }
    let now = tx.now();
    tx.execute(
        "UPDATE expenses SET reimbursed = 1, reimbursed_at = ?1, status = 'reimbursed', updated_at = ?1
         WHERE id = ?2",
        params![now, old.id],
    )?;
    let expense = get(tx, old.id)?;
    tx.log(
        Change::updated("expense", old.id, &expense.title)
            .before(old)
            .after(&expense),
    )?;
    tx.event_for(
        "expense.reimbursed",
        twb_core::serde_json::json!({"id": old.id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

/// The API v1 DELETE: an expense is not deleted, it is rejected.
pub fn soft_reject(tx: &Tx, old: &Expense) -> Result<Expense> {
    tx.execute(
        "UPDATE expenses SET status = 'rejected', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), old.id],
    )?;
    let expense = get(tx, old.id)?;
    tx.log(
        Change::updated("expense", old.id, &expense.title)
            .describe("Rejected the expense")
            .before(old)
            .after(&expense),
    )?;
    tx.event_for(
        "expense.rejected",
        twb_core::serde_json::json!({"id": old.id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

/// Deletes the row for good (the old screen action).
pub fn hard_delete(tx: &Tx, old: &Expense) -> Result<()> {
    tx.execute("DELETE FROM expenses WHERE id = ?1", [old.id])?;
    tx.log(Change::deleted("expense", old.id, &old.title).before(old))?;
    tx.event_for(
        "expense.deleted",
        twb_core::serde_json::json!({"id": old.id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )
}

pub fn set_status(tx: &Tx, old: &Expense, status: Status) -> Result<Expense> {
    tx.execute(
        "UPDATE expenses SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![status, tx.now(), old.id],
    )?;
    let expense = get(tx, old.id)?;
    tx.log(
        Change::updated("expense", old.id, &expense.title)
            .before(old)
            .after(&expense),
    )?;
    tx.event_for(
        "expense.updated",
        twb_core::serde_json::json!({"id": old.id}),
        &Audience::new()
            .user(old.user_id)
            .or_can("view_all_time_entries"),
    )?;
    Ok(expense)
}

/// The numbers of the expense dashboard for a date range.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CategoryStat {
    pub category: String,
    pub total_amount: Dec4,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Dashboard {
    pub total_expenses: i64,
    pub total_amount: Dec4,
    pub pending_count: i64,
    pub approved_count: i64,
    pub rejected_count: i64,
    pub reimbursed_count: i64,
    pub pending_reimbursement: i64,
    pub category_stats: Vec<CategoryStat>,
    pub recent_expenses: Vec<Expense>,
    pub start_date: Date,
    pub end_date: Date,
}

/// The dashboard of the own expenses, or of all for an administrator who sees prices.
pub fn dashboard(r: &Reader, user: &User, start: Date, end: Date) -> Result<Dashboard> {
    let all = user.is_admin && user.see_prices();
    let own = if all { "" } else { " AND user_id = ?" };
    let with_own = |mut values: Vec<Sql>| -> Vec<Sql> {
        if !all {
            values.push(Sql::Integer(user.id));
        }
        values
    };
    let range = "expense_date >= ? AND expense_date <= ?";
    let total_values = with_own(vec![
        Sql::Text(start.to_string()),
        Sql::Text(end.to_string()),
    ]);
    let total_amount: Dec4 = r.query_row(
        &format!(
            "SELECT coalesce(sum(amount + coalesce(tax_amount, 0)), 0) FROM expenses WHERE {range}{own}"
        ),
        params_from_iter(total_values),
        |row| row.get(0),
    )?;
    let count_values = with_own(vec![
        Sql::Text("approved".to_owned()),
        Sql::Text(start.to_string()),
        Sql::Text(end.to_string()),
    ]);
    let counts: (i64, i64, i64, i64, i64, i64) = r.query_row(
        &format!(
            "SELECT count(*),
                    coalesce(sum(status = 'pending'), 0),
                    coalesce(sum(status = 'approved'), 0),
                    coalesce(sum(status = 'rejected'), 0),
                    coalesce(sum(status = 'reimbursed'), 0),
                    coalesce(sum(status = ? AND reimbursable = 1 AND reimbursed = 0), 0)
             FROM expenses WHERE {range}{own}"
        ),
        params_from_iter(count_values),
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        },
    )?;
    let category_values = with_own(vec![
        Sql::Text(start.to_string()),
        Sql::Text(end.to_string()),
    ]);
    let mut q = r.prepare(&format!(
        "SELECT category, coalesce(sum(amount + coalesce(tax_amount, 0)), 0), count(*)
         FROM expenses WHERE {range}{own} GROUP BY category ORDER BY category"
    ))?;
    let category_stats = q
        .query_map(params_from_iter(category_values), |row| {
            Ok(CategoryStat {
                category: row.get(0)?,
                total_amount: row.get(1)?,
                count: row.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let recent_values = with_own(vec![
        Sql::Text(start.to_string()),
        Sql::Text(end.to_string()),
    ]);
    let mut recent_q = r.prepare(&format!(
        "SELECT {SELECT} FROM {FROM} WHERE e.expense_date >= ? AND e.expense_date <= ?{} ORDER BY e.expense_date DESC, e.id DESC LIMIT 10",
        if all { "" } else { " AND e.user_id = ?" }
    ))?;
    let recent_expenses = recent_q
        .query_map(params_from_iter(recent_values), read_expense)?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(Dashboard {
        total_expenses: counts.0,
        total_amount,
        pending_count: counts.1,
        approved_count: counts.2,
        rejected_count: counts.3,
        reimbursed_count: counts.4,
        pending_reimbursement: counts.5,
        category_stats,
        recent_expenses,
        start_date: start,
        end_date: end,
    })
}

/// The filters of the expense report (`GET /api/v1/reports/expenses`).
#[derive(Debug, Clone)]
pub struct ReportFilter {
    pub start: Date,
    pub end: Date,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub category: Option<String>,
    pub status: Option<Status>,
}

impl ReportFilter {
    fn where_sql(&self) -> (String, Vec<Sql>) {
        let mut clauses = vec![
            "e.expense_date >= ?".to_owned(),
            "e.expense_date <= ?".to_owned(),
        ];
        let mut values = vec![
            Sql::Text(self.start.to_string()),
            Sql::Text(self.end.to_string()),
        ];
        if let Some(pid) = self.project_id {
            clauses.push("e.project_id = ?".to_owned());
            values.push(Sql::Integer(pid));
        }
        if let Some(uid) = self.user_id {
            clauses.push("e.user_id = ?".to_owned());
            values.push(Sql::Integer(uid));
        }
        if let Some(category) = &self.category {
            clauses.push("e.category = ?".to_owned());
            values.push(Sql::Text(category.clone()));
        }
        if let Some(status) = self.status {
            clauses.push("e.status = ?".to_owned());
            values.push(Sql::Text(status.as_str().to_owned()));
        }
        (clauses.join(" AND "), values)
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportFilters {
    pub start_date: Date,
    pub end_date: Date,
    pub project_id: Option<i64>,
    pub user_id: Option<i64>,
    pub category: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectTotal {
    pub project_id: Option<i64>,
    pub total_amount: Dec4,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserTotal {
    pub user_id: i64,
    pub total_amount: Dec4,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CategoryTotal {
    pub category: String,
    pub total_amount: Dec4,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ExpenseReport {
    pub filters: ReportFilters,
    pub total_amount: Dec4,
    pub count: i64,
    pub by_project: Vec<ProjectTotal>,
    pub by_user: Vec<UserTotal>,
    pub by_category: Vec<CategoryTotal>,
}

pub fn report(r: &Reader, filter: &ReportFilter) -> Result<ExpenseReport> {
    let (where_sql, values) = filter.where_sql();
    let (total, count): (Dec4, i64) = r.query_row(
        &format!(
            "SELECT coalesce(sum(e.amount + coalesce(e.tax_amount, 0)), 0), count(*)
             FROM expenses e WHERE {where_sql}"
        ),
        params_from_iter(values.clone()),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut q = r.prepare(&format!(
        "SELECT e.project_id, coalesce(sum(e.amount + coalesce(e.tax_amount, 0)), 0), count(*)
         FROM expenses e WHERE {where_sql} GROUP BY e.project_id ORDER BY e.project_id"
    ))?;
    let by_project = q
        .query_map(params_from_iter(values.clone()), |row| {
            Ok(ProjectTotal {
                project_id: row.get(0)?,
                total_amount: row.get(1)?,
                count: row.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut q = r.prepare(&format!(
        "SELECT e.user_id, coalesce(sum(e.amount + coalesce(e.tax_amount, 0)), 0), count(*)
         FROM expenses e WHERE {where_sql} GROUP BY e.user_id ORDER BY e.user_id"
    ))?;
    let by_user = q
        .query_map(params_from_iter(values.clone()), |row| {
            Ok(UserTotal {
                user_id: row.get(0)?,
                total_amount: row.get(1)?,
                count: row.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut q = r.prepare(&format!(
        "SELECT e.category, coalesce(sum(e.amount + coalesce(e.tax_amount, 0)), 0), count(*)
         FROM expenses e WHERE {where_sql} GROUP BY e.category ORDER BY e.category"
    ))?;
    let by_category = q
        .query_map(params_from_iter(values), |row| {
            Ok(CategoryTotal {
                category: row.get(0)?,
                total_amount: row.get(1)?,
                count: row.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    Ok(ExpenseReport {
        filters: ReportFilters {
            start_date: filter.start,
            end_date: filter.end,
            project_id: filter.project_id,
            user_id: filter.user_id,
            category: filter.category.clone(),
            status: filter.status.map(|s| s.as_str().to_owned()),
        },
        total_amount: total,
        count,
        by_project,
        by_user,
        by_category,
    })
}

/// What the expense screens need for their lists of choices.
#[derive(Debug, Clone, Serialize, TS)]
pub struct NamedChoice {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectChoice {
    pub id: i64,
    pub name: String,
    pub client_id: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserChoice {
    pub id: i64,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct StatusChoice {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Choices {
    pub categories: Vec<String>,
    pub payment_methods: Vec<String>,
    pub statuses: Vec<StatusChoice>,
    pub projects: Vec<ProjectChoice>,
    pub clients: Vec<NamedChoice>,
    pub users: Vec<UserChoice>,
}

pub fn choices(r: &Reader, user: &User) -> Result<Choices> {
    let mut categories: Vec<String> = rules::LEGACY_CATEGORIES
        .iter()
        .map(|c| (*c).to_owned())
        .collect();
    for category in categories::active(r)? {
        let key = rules::legacy_key(&category.name);
        if !key.is_empty() && !categories.contains(&key) {
            categories.push(key);
        }
    }
    let payment_methods = rules::PAYMENT_METHODS
        .iter()
        .map(|m| (*m).to_owned())
        .collect();
    let statuses = rules::statuses_with_names()
        .into_iter()
        .map(|(value, label)| StatusChoice {
            value: value.to_owned(),
            label: label.to_owned(),
        })
        .collect();
    let mut q = r.prepare(
        "SELECT id, name, client_id FROM projects WHERE status = 'active' ORDER BY name",
    )?;
    let projects = q
        .query_map([], |row| {
            Ok(ProjectChoice {
                id: row.get(0)?,
                name: row.get(1)?,
                client_id: row.get(2)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut q = r.prepare("SELECT id, name FROM clients WHERE status = 'active' ORDER BY name")?;
    let clients = q
        .query_map([], |row| {
            Ok(NamedChoice {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let mut users = Vec::new();
    if user.is_admin || user.can_any(&["view_all_time_entries", "approve_expenses"]) {
        let mut q = r.prepare(
            "SELECT id, username, coalesce(nullif(trim(full_name), ''), username) FROM users
             WHERE is_active = 1 ORDER BY username",
        )?;
        users = q
            .query_map([], |row| {
                Ok(UserChoice {
                    id: row.get(0)?,
                    username: row.get(1)?,
                    name: row.get(2)?,
                })
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    }
    Ok(Choices {
        categories,
        payment_methods,
        statuses,
        projects,
        clients,
        users,
    })
}

/// One expense in the "all my data" export, with the keys of old `_expense_to_dict`.
#[derive(Debug, Clone, Serialize)]
pub struct ExportedExpense {
    pub id: i64,
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub category_id: Option<i64>,
    pub amount: Dec4,
    pub currency: String,
    pub description: Option<String>,
    pub date: Date,
    pub billable: bool,
    pub created_at: Instant,
}

pub fn export_of_user(r: &Reader, user_id: i64) -> Result<Vec<ExportedExpense>> {
    let mut q = r.prepare(
        "SELECT id, user_id, project_id, amount, currency_code, description, expense_date, billable, created_at
         FROM expenses WHERE user_id = ?1 ORDER BY expense_date, id",
    )?;
    let rows = q.query_map([user_id], |row| {
        Ok(ExportedExpense {
            id: row.get(0)?,
            user_id: row.get(1)?,
            project_id: row.get(2)?,
            category_id: None,
            amount: row.get(3)?,
            currency: row.get(4)?,
            description: row.get(5)?,
            date: row.get(6)?,
            billable: row.get(7)?,
            created_at: row.get(8)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One category in the "all my data" export (`_expense_category_to_dict`).
#[derive(Debug, Clone, Serialize)]
pub struct ExportedCategory {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
}

pub fn export_categories(r: &Reader) -> Result<Vec<ExportedCategory>> {
    let mut q = r.prepare("SELECT id, name, description FROM expense_categories ORDER BY id")?;
    let rows = q.query_map([], |row| {
        Ok(ExportedCategory {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The budget alerts of a period: `(category, utilization)` for the active categories over it.
pub fn over_budget(r: &Reader, period: &str) -> Result<Vec<(ExpenseCategory, rules::Utilization)>> {
    categories::over_budget(r, period)
}

/// The counts of the statuses for the filter, with the category of each as the dashboard shows.
pub fn count_by_status(r: &Reader, filter: &ExpenseFilter) -> Result<BTreeMap<&'static str, i64>> {
    let (where_sql, values) = filter.where_sql(None);
    let mut q = r.prepare(&format!(
        "SELECT status, count(*) FROM expenses e WHERE {where_sql} GROUP BY status"
    ))?;
    let mut out = BTreeMap::new();
    for row in q.query_map(params_from_iter(values), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })? {
        let (status, count) = row?;
        let key = match status.as_str() {
            "pending" => "pending",
            "approved" => "approved",
            "rejected" => "rejected",
            "reimbursed" => "reimbursed",
            _ => "other",
        };
        *out.entry(key).or_insert(0) += count;
    }
    Ok(out)
}
