//! The expense side of moving in from Harvest (`app/services/harvest_move/load_money.py`):
//! receipt copies, the expense checks of the money report, and loading categories and expenses.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Audience, Change, Date, Dec4, Error, Reader, Result, Tx, files};

use crate::categories::{self, CategoryValues};
use crate::store;

/// Kinds of receipt files that a Harvest export may contain (`RECEIPT_EXTENSIONS`).
pub const RECEIPT_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "pdf"];
/// The fields compared between Harvest and the database (`EXPENSE_DIFFERENCE_FIELDS`).
pub const EXPENSE_DIFFERENCE_FIELDS: [&str; 3] = ["currency", "amount", "uninvoiced_billable"];
/// The folder of receipts with core files.
pub const RECEIPT_FOLDER: &str = "receipts";
/// Receipt uploads of a Harvest export, including webp.
pub const HARVEST_RECEIPT_RULES: files::Rules = files::Rules {
    max_bytes: 10 * 1024 * 1024,
    extensions: &["png", "jpg", "jpeg", "gif", "webp", "pdf"],
};

fn text_of(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => {
            let text = s.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "True" } else { "False" }.to_owned()),
        _ => None,
    }
}

fn id_str(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => {
            let text = s.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn linked_id(row: &Value, key: &str) -> Option<String> {
    let reference = row.get(key)?;
    if !reference.is_object() {
        return None;
    }
    id_str(reference.get("id"))
}

fn dec_value(value: Option<&Value>) -> Dec4 {
    match value {
        Some(v) if !v.is_null() => serde_json::from_value::<Dec4>(v.clone()).unwrap_or(Dec4::ZERO),
        _ => Dec4::ZERO,
    }
}

/// A receipt to copy from a Harvest export into the files of the program (`ReceiptCopyTask`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReceiptCopyTask {
    pub harvest_id: String,
    pub export_folder: PathBuf,
    pub source_relative: String,
}

/// A receipt that was copied: its Harvest id and the path in core files.
#[derive(Debug, Clone, PartialEq)]
pub struct CopiedReceipt {
    pub harvest_id: String,
    pub stored_path: String,
}

fn safe_relative(value: &str) -> std::result::Result<PathBuf, String> {
    let normal = value.replace('\\', "/");
    let path = Path::new(&normal);
    let parts: Vec<&std::ffi::OsStr> = path
        .components()
        .map(|c| match c {
            Component::Normal(part) => Ok(part),
            _ => Err("the path leaves the export folder".to_owned()),
        })
        .collect::<std::result::Result<_, String>>()?;
    if parts.is_empty() {
        return Err("the path is empty".to_owned());
    }
    Ok(parts.iter().collect())
}

/// Checks a receipt of the export and makes its copy task (`_prepare_receipt`).
/// `Err` is the old warning text.
pub fn prepare_receipt(
    harvest_id: &str,
    export_folder: &Path,
    relative: Option<&str>,
    has_receipt: bool,
) -> std::result::Result<Option<ReceiptCopyTask>, String> {
    if let Some(relative) = relative.map(str::trim).filter(|r| !r.is_empty()) {
        let clean = safe_relative(relative).map_err(|reason| {
            format!("Harvest expense {harvest_id}: receipt was not copied ({reason}).")
        })?;
        let source = export_folder.join(&clean);
        let extension = source
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !RECEIPT_EXTENSIONS.contains(&extension.as_str()) {
            return Err(format!(
                "Harvest expense {harvest_id}: receipt was not copied (receipt file type is not allowed)."
            ));
        }
        if !source.is_file() {
            return Err(format!(
                "Harvest expense {harvest_id}: receipt was not copied (the file is not in the export)."
            ));
        }
        return Ok(Some(ReceiptCopyTask {
            harvest_id: harvest_id.to_owned(),
            export_folder: export_folder.to_owned(),
            source_relative: relative.replace('\\', "/"),
        }));
    }
    if has_receipt {
        return Err(format!(
            "Harvest expense {harvest_id}: the receipt is in Harvest but was not saved in the export."
        ));
    }
    Ok(None)
}

/// Copies scheduled receipts into core files; on failure removes the copies already made
/// (`copy_receipts`).
pub async fn copy_receipts(
    files: &files::Files,
    tasks: &[ReceiptCopyTask],
) -> Result<Vec<CopiedReceipt>> {
    let mut copied = Vec::with_capacity(tasks.len());
    let cleanup = |copied: &[CopiedReceipt]| {
        let paths: Vec<String> = copied.iter().map(|c| c.stored_path.clone()).collect();
        let files = files.clone();
        async move {
            for path in paths {
                let _ = files.delete(&path).await;
            }
        }
    };
    for task in tasks {
        let source = match safe_relative(&task.source_relative) {
            Ok(rel) => task.export_folder.join(rel),
            Err(reason) => {
                cleanup(&copied).await;
                return Err(Error::invalid(format!(
                    "Harvest expense {}: receipt was not copied ({reason}).",
                    task.harvest_id
                )));
            }
        };
        let bytes = match std::fs::read(&source) {
            Ok(bytes) => bytes,
            Err(e) => {
                cleanup(&copied).await;
                return Err(Error::internal(e));
            }
        };
        let name = task
            .source_relative
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("receipt")
            .to_owned();
        match files
            .save(RECEIPT_FOLDER, &name, &bytes, HARVEST_RECEIPT_RULES)
            .await
        {
            Ok(stored) => copied.push(CopiedReceipt {
                harvest_id: task.harvest_id.clone(),
                stored_path: stored.path,
            }),
            Err(e) => {
                cleanup(&copied).await;
                return Err(e);
            }
        }
    }
    Ok(copied)
}

/// Removes receipt files copied for a transaction that was not committed (`remove_receipts`).
pub async fn remove_receipts(files: &files::Files, stored_paths: &[String]) {
    for path in stored_paths {
        let _ = files.delete(path).await;
    }
}

/// One side (Harvest export or database) of an expense check in the money report.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpenseCheck {
    pub currency: String,
    pub amount: Dec4,
    pub uninvoiced_billable: bool,
}

/// One line of the differences of an expense (`_different_expense_rows`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExpenseDiff {
    pub harvest_id: String,
    pub bill_number: Option<String>,
    pub field: String,
    pub harvest_value: Value,
    pub stored_value: Value,
}

/// The bill a Harvest expense names (`_expense_bill_number`): its own number, else the number of its
/// invoice in the export, else the number of the local invoice it is on.
pub fn expense_bill_number(
    raw: &Value,
    expense_invoice_id: Option<i64>,
    db_invoice_numbers: &HashMap<i64, String>,
    invoice_by_harvest: &HashMap<String, String>,
) -> Option<String> {
    if let Some(invoice) = raw.get("invoice").filter(|v| v.is_object())
        && let Some(number) = text_of(invoice.get("number"))
    {
        return Some(number);
    }
    if let Some(harvest_id) = linked_id(raw, "invoice")
        && let Some(number) = invoice_by_harvest.get(&harvest_id)
    {
        return Some(number.clone());
    }
    if let Some(invoice_id) = expense_invoice_id
        && let Some(number) = db_invoice_numbers.get(&invoice_id)
    {
        return Some(number.clone());
    }
    None
}

fn value_of_check(field: &str, check: &ExpenseCheck) -> Value {
    match field {
        "currency" => Value::String(check.currency.clone()),
        "amount" => serde_json::to_value(check.amount).unwrap_or(Value::Null),
        _ => Value::Bool(check.uninvoiced_billable),
    }
}

fn check_differs(field: &str, a: &ExpenseCheck, b: &ExpenseCheck) -> bool {
    match field {
        "currency" => a.currency != b.currency,
        "amount" => a.amount != b.amount,
        _ => a.uninvoiced_billable != b.uninvoiced_billable,
    }
}

/// The expenses where the export and the database differ (`_different_expense_rows`).
pub fn different_expense_rows(
    raw_expenses: &[Value],
    file_checks: &BTreeMap<String, ExpenseCheck>,
    database_checks: &BTreeMap<String, ExpenseCheck>,
    expense_invoice_ids: &HashMap<String, i64>,
    db_invoice_numbers: &HashMap<i64, String>,
    invoice_by_harvest: &HashMap<String, String>,
) -> Vec<ExpenseDiff> {
    let mut raw_by_id: HashMap<String, &Value> = HashMap::new();
    for (index, row) in raw_expenses.iter().enumerate() {
        let key = id_str(row.get("id")).unwrap_or_else(|| format!("__missing_expense_{index}"));
        raw_by_id.insert(key, row);
    }
    let mut ids: Vec<&String> = file_checks.keys().chain(database_checks.keys()).collect();
    ids.sort();
    ids.dedup();
    let empty = json!({});
    let mut rows = Vec::new();
    for harvest_id in ids {
        let raw = raw_by_id.get(harvest_id).copied().unwrap_or(&empty);
        let bill_number = expense_bill_number(
            raw,
            expense_invoice_ids.get(harvest_id).copied(),
            db_invoice_numbers,
            invoice_by_harvest,
        );
        let file_check = file_checks.get(harvest_id);
        let stored_check = database_checks.get(harvest_id);
        match (file_check, stored_check) {
            (None, Some(stored)) => rows.push(ExpenseDiff {
                harvest_id: harvest_id.clone(),
                bill_number,
                field: "missing".to_owned(),
                harvest_value: Value::Null,
                stored_value: serde_json::to_value(stored.amount).unwrap_or(Value::Null),
            }),
            (Some(file), None) => rows.push(ExpenseDiff {
                harvest_id: harvest_id.clone(),
                bill_number,
                field: "missing".to_owned(),
                harvest_value: serde_json::to_value(file.amount).unwrap_or(Value::Null),
                stored_value: Value::Null,
            }),
            (Some(file), Some(stored)) => {
                for field in EXPENSE_DIFFERENCE_FIELDS {
                    if check_differs(field, file, stored) {
                        rows.push(ExpenseDiff {
                            harvest_id: harvest_id.clone(),
                            bill_number: bill_number.clone(),
                            field: field.to_owned(),
                            harvest_value: value_of_check(field, file),
                            stored_value: value_of_check(field, stored),
                        });
                    }
                }
            }
            (None, None) => {}
        }
    }
    rows
}

/// What one run of the Harvest money load knows and counts.
#[derive(Debug, Default)]
pub struct HarvestLoad {
    pub admin_user_id: i64,
    pub approval_feature: bool,
    pub default_currency: String,
    pub export_folder: PathBuf,
    /// `(kind, harvest id)` to the local row id.
    pub map: BTreeMap<(String, String), i64>,
    /// Data kept with a map row (project currency, receipt file name, and so on).
    pub map_data: BTreeMap<(String, String), Value>,
    /// The Harvest `files.json`: `receipts` holds the receipt path of each Harvest expense.
    pub files_index: Value,
    pub created: BTreeMap<&'static str, i64>,
    pub already_there: BTreeMap<&'static str, i64>,
    pub skipped: BTreeMap<&'static str, i64>,
    pub warnings: Vec<String>,
    pub receipt_copy_tasks: Vec<ReceiptCopyTask>,
    pub receipt_missing_ids: Vec<String>,
}

impl HarvestLoad {
    fn bump(map: &mut BTreeMap<&'static str, i64>, key: &'static str) {
        *map.entry(key).or_insert(0) += 1;
    }
}

fn map_data_currency(
    load: &HarvestLoad,
    kind: &str,
    harvest_id: Option<&String>,
) -> Option<String> {
    let id = harvest_id?;
    let data = load.map_data.get(&(kind.to_owned(), id.clone()))?;
    text_of(data.get("currency"))
}

fn receipt_path_for(load: &HarvestLoad, harvest_id: &str) -> Option<String> {
    let entry = load.files_index.get("receipts")?.get(harvest_id)?;
    entry.get("path").and_then(Value::as_str).map(str::to_owned)
}

/// Loads the Harvest expense categories (`_load_expense_categories`).
pub fn load_expense_categories(
    tx: &Tx,
    load: &mut HarvestLoad,
    rows: &[Value],
    existing_categories: &mut BTreeMap<String, i64>,
) -> Result<()> {
    for row in rows {
        let Some(harvest_id) = id_str(row.get("id")) else {
            HarvestLoad::bump(&mut load.skipped, "expense_categories");
            load.warnings
                .push("Skipped a Harvest expense category without an id.".to_owned());
            continue;
        };
        if load
            .map
            .contains_key(&("expense_category".to_owned(), harvest_id.clone()))
        {
            HarvestLoad::bump(&mut load.already_there, "expense_categories");
            continue;
        }
        let (_, created) =
            ensure_expense_category(tx, load, row, existing_categories, &harvest_id)?;
        if created {
            HarvestLoad::bump(&mut load.created, "expense_categories");
        } else {
            HarvestLoad::bump(&mut load.already_there, "expense_categories");
        }
    }
    Ok(())
}

/// Makes the category of a Harvest category row when it is missing (`_ensure_expense_category`).
pub fn ensure_expense_category(
    tx: &Tx,
    load: &mut HarvestLoad,
    row: &Value,
    existing_categories: &mut BTreeMap<String, i64>,
    harvest_id: &str,
) -> Result<(i64, bool)> {
    let key = ("expense_category".to_owned(), harvest_id.to_owned());
    if let Some(local_id) = load.map.get(&key).copied()
        && categories::find(tx, local_id)?.is_some()
    {
        return Ok((local_id, false));
    }
    let raw_name = text_of(row.get("name")).unwrap_or_default();
    let raw_name = if raw_name.is_empty() {
        format!("Harvest Expense Category {harvest_id}")
    } else {
        raw_name
    };
    let mut long_name = false;
    let mut name: String = raw_name.chars().take(100).collect();
    if raw_name.chars().count() > 100 {
        long_name = true;
        name = name.trim().to_owned();
    }
    if long_name {
        load.warnings.push(format!(
            "Harvest expense category {harvest_id}: name was shortened to 100 characters."
        ));
    }
    let lower = name.to_lowercase();
    let is_active = row
        .get("is_active")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let (id, created) = match existing_categories.get(&lower).copied() {
        Some(id) => (id, false),
        None => {
            let category = categories::create(
                tx,
                CategoryValues {
                    name: name.clone(),
                    is_active,
                    ..CategoryValues::default()
                },
            )?;
            existing_categories.insert(lower, category.id);
            (category.id, true)
        }
    };
    load.map.insert(key, id);
    Ok((id, created))
}

fn parse_date_value(value: Option<&Value>) -> Option<Date> {
    let text = text_of(value)?;
    let head: String = text.chars().take(10).collect();
    Date::parse(&head).ok()
}

fn exists(tx: &Tx, table: &'static str, id: i64) -> Result<bool> {
    Ok(tx.query_row(
        &format!("SELECT count(*) > 0 FROM {table} WHERE id = ?1"),
        [id],
        |row| row.get(0),
    )?)
}

fn project_client(tx: &Tx, project_id: i64) -> Result<Option<i64>> {
    Ok(tx
        .query_row(
            "SELECT client_id FROM projects WHERE id = ?1",
            [project_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Loads the Harvest expenses (`_load_expenses`). Receipts are copied after the commit and their
/// paths set with [`set_copied_receipts`].
pub fn load_expenses(
    tx: &Tx,
    load: &mut HarvestLoad,
    rows: &[Value],
    existing_categories: &mut BTreeMap<String, i64>,
) -> Result<()> {
    let now = tx.now();
    for row in rows {
        let Some(harvest_id) = id_str(row.get("id")) else {
            HarvestLoad::bump(&mut load.skipped, "expenses");
            load.warnings
                .push("Skipped a Harvest expense without an id.".to_owned());
            continue;
        };
        let receipt_ref = row.get("receipt").filter(|v| v.is_object());
        let receipt_file_name = receipt_ref.and_then(|r| text_of(r.get("file_name")));
        let has_receipt = receipt_ref.is_some_and(|r| {
            ["url", "file_name", "file_size", "content_type"]
                .iter()
                .any(|key| match r.get(*key) {
                    None | Some(Value::Null) => false,
                    Some(Value::String(s)) => !s.is_empty(),
                    Some(_) => true,
                })
        });
        let receipt_relative = receipt_path_for(load, &harvest_id);
        let map_key = ("expense".to_owned(), harvest_id.clone());
        if let Some(local_id) = load.map.get(&map_key).copied() {
            HarvestLoad::bump(&mut load.already_there, "expenses");
            if let Some(existing) = store::find(tx, local_id)?
                && existing.receipt_path.is_none()
            {
                match prepare_receipt(
                    &harvest_id,
                    &load.export_folder,
                    receipt_relative.as_deref(),
                    has_receipt,
                ) {
                    Ok(Some(task)) => load.receipt_copy_tasks.push(task),
                    Ok(None) => {}
                    Err(warning) => {
                        load.receipt_missing_ids.push(harvest_id.clone());
                        load.warnings.push(warning);
                    }
                }
            }
            continue;
        }
        let Some(expense_date) = parse_date_value(row.get("spent_date")) else {
            HarvestLoad::bump(&mut load.skipped, "expenses");
            load.warnings.push(format!(
                "Skipped Harvest expense {harvest_id}: spent_date is missing or invalid."
            ));
            continue;
        };
        let category_ref = row
            .get("expense_category")
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        let category_harvest_id = id_str(category_ref.get("id"));
        let mut category_id: Option<i64> = None;
        if let Some(category_harvest_id) = category_harvest_id.clone() {
            if let Some(local_id) = load
                .map
                .get(&("expense_category".to_owned(), category_harvest_id.clone()))
                .copied()
                && categories::find(tx, local_id)?.is_some()
            {
                category_id = Some(local_id);
            } else {
                let (id, created) = ensure_expense_category(
                    tx,
                    load,
                    &category_ref,
                    existing_categories,
                    &category_harvest_id,
                )?;
                category_id = Some(id);
                if created {
                    HarvestLoad::bump(&mut load.created, "expense_categories");
                } else {
                    HarvestLoad::bump(&mut load.already_there, "expense_categories");
                }
            }
        }
        let category_name = match category_id {
            Some(id) => categories::find(tx, id)?
                .map(|c| c.name)
                .unwrap_or_else(|| "Other".to_owned()),
            None => {
                let name = text_of(category_ref.get("name")).unwrap_or_default();
                if name.is_empty() {
                    "Other".to_owned()
                } else {
                    name
                }
            }
        };
        let category_name = if category_name.trim().is_empty() {
            "Other".to_owned()
        } else {
            category_name.trim().to_owned()
        };
        let mut truncated = false;
        let category_text: String = category_name.chars().take(50).collect();
        if category_name.chars().count() > 50 {
            truncated = true;
        }
        if truncated {
            load.warnings.push(format!(
                "Harvest expense {harvest_id}: category name is longer than 50 characters; the expense category text was shortened."
            ));
        }
        let notes_text = text_of(row.get("notes")).unwrap_or_default();
        let mut title_parts = vec![category_name.clone()];
        if !notes_text.is_empty() {
            title_parts.push(notes_text.chars().take(100).collect());
        }
        let title: String = title_parts
            .join(" ")
            .trim()
            .chars()
            .take(200)
            .collect::<String>()
            .trim_end()
            .to_owned();

        let user_harvest_id = linked_id(row, "user");
        let mut user_id = load.admin_user_id;
        if let Some(hid) = &user_harvest_id
            && let Some(local_id) = load.map.get(&("user".to_owned(), hid.clone())).copied()
            && exists(tx, "users", local_id)?
        {
            user_id = local_id;
        }
        let project_harvest_id = linked_id(row, "project");
        let mut project_id: Option<i64> = None;
        if let Some(hid) = &project_harvest_id
            && let Some(local_id) = load.map.get(&("project".to_owned(), hid.clone())).copied()
            && exists(tx, "projects", local_id)?
        {
            project_id = Some(local_id);
        }
        if project_harvest_id.is_some() && project_id.is_none() {
            load.warnings.push(format!(
                "Harvest expense {harvest_id}: project {} is not in the import; the expense was loaded without a project.",
                project_harvest_id.clone().unwrap_or_default()
            ));
        }
        let client_harvest_id = linked_id(row, "client");
        let mut client_id: Option<i64> = None;
        if let Some(hid) = &client_harvest_id
            && let Some(local_id) = load.map.get(&("client".to_owned(), hid.clone())).copied()
            && exists(tx, "clients", local_id)?
        {
            client_id = Some(local_id);
        }
        if client_id.is_none()
            && let Some(pid) = project_id
        {
            client_id = project_client(tx, pid)?;
        }
        let project_currency = map_data_currency(load, "project", project_harvest_id.as_ref());
        let client_currency = map_data_currency(load, "client", client_harvest_id.as_ref());
        let currency = crate::invoice::raw_expense_currency(
            project_currency.as_deref(),
            client_currency.as_deref(),
            &load.default_currency,
        );
        let is_billed = row
            .get("is_billed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut invoice_id: Option<i64> = None;
        if is_billed {
            let invoice_harvest_id = linked_id(row, "invoice");
            if let Some(hid) = &invoice_harvest_id
                && let Some(local_id) = load.map.get(&("invoice".to_owned(), hid.clone())).copied()
                && exists(tx, "invoices", local_id)?
            {
                invoice_id = Some(local_id);
            } else if invoice_harvest_id.is_some() {
                load.warnings.push(format!(
                    "Harvest expense {harvest_id} is billed but its invoice is not in the import."
                ));
            }
        }
        let approval_status = text_of(row.get("approval_status"))
            .unwrap_or_default()
            .to_lowercase();
        let status = if is_billed || !load.approval_feature || approval_status == "approved" {
            "approved"
        } else {
            "pending"
        };
        let amount = dec_value(row.get("total_cost"));
        let billable = row
            .get("billable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let notes = text_of(row.get("notes"));
        tx.execute(
            "INSERT INTO expenses (user_id, project_id, client_id, title, category, amount, currency_code,
                 tax_amount, tax_rate, status, billable, reimbursable, invoiced, invoice_id, expense_date,
                 notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, ?8, ?9, 0, ?10, ?11, ?12, ?13, ?14, ?14)",
            params![
                user_id,
                project_id,
                client_id,
                title,
                category_text,
                amount,
                currency,
                status,
                billable,
                if is_billed { 1 } else { 0 },
                invoice_id,
                expense_date,
                notes,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let expense = store::get(tx, id)?;
        tx.log(
            Change::created("expense", id, &expense.title)
                .describe("Loaded an expense from Harvest")
                .after(&expense),
        )?;
        tx.event_for(
            "expense.created",
            json!({"id": id, "user_id": user_id, "source": "harvest"}),
            &Audience::new()
                .user(user_id)
                .or_can("view_all_time_entries"),
        )?;
        load.map.insert(map_key.clone(), id);
        load.map_data.insert(
            map_key,
            json!({
                "units": row.get("units"),
                "receipt_file_name": receipt_file_name,
                "is_locked": row.get("is_locked"),
                "locked_reason": row.get("locked_reason"),
                "approval_status": row.get("approval_status"),
                "is_billed": is_billed,
            }),
        );
        match prepare_receipt(
            &harvest_id,
            &load.export_folder,
            receipt_relative.as_deref(),
            has_receipt,
        ) {
            Ok(Some(task)) => load.receipt_copy_tasks.push(task),
            Ok(None) => {}
            Err(warning) => {
                load.receipt_missing_ids.push(harvest_id.clone());
                load.warnings.push(warning);
            }
        }
        HarvestLoad::bump(&mut load.created, "expenses");
    }
    Ok(())
}

/// Writes the receipt paths of copied receipts onto the loaded expenses (`set_copied_receipts`).
pub fn set_copied_receipts(tx: &Tx, load: &HarvestLoad, copied: &[CopiedReceipt]) -> Result<()> {
    for receipt in copied {
        if let Some(local_id) = load
            .map
            .get(&("expense".to_owned(), receipt.harvest_id.clone()))
            .copied()
        {
            tx.execute(
                "UPDATE expenses SET receipt_path = ?1, updated_at = ?2 WHERE id = ?3",
                params![receipt.stored_path, tx.now(), local_id],
            )?;
        }
    }
    Ok(())
}

/// The categories of the database by lowercase name, for the Harvest load.
pub fn categories_by_name(r: &Reader) -> Result<BTreeMap<String, i64>> {
    let mut out = BTreeMap::new();
    for category in categories::list(r, true)? {
        out.insert(category.name.trim().to_lowercase(), category.id);
    }
    Ok(out)
}
