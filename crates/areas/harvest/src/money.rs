//! Load Harvest project fees, invoices, lines, payments and expenses, and compare the money
//! (`app/services/harvest_move/load_money.py`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value, json};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Dec4, Error, Instant, Result, Tx};
use twb_expenses::harvest::{self as eh, CopiedReceipt, ExpenseCheck};
use twb_prices::fees::FeeInput;

use crate::load::{
    Context, bool_of, dec_of, dec_or_zero, id_str, json_facts, linked_id, local_ids, ref_id,
    safe_date, text_value,
};
use crate::report::{
    ClosedBills, ClosedSide, CountTotal, DifferenceRow, DifferentRows, ExpenseGroups, ExpenseSide,
    FeeSide, FeesSide, InvoiceGroups, InvoiceSide, InvoiceTotals, KindCounts, RetainersSide,
    UninvoicedExpenses,
};

const NO_REMINDER_POLICY_NAME: &str = "Harvest bills: no reminders";

#[derive(Debug, Clone)]
pub struct FeeCandidate {
    pub map_id: String,
    pub name: String,
    pub fee_date: Date,
    pub raw_amount: Value,
}

pub struct MoneyParts {
    pub ok: bool,
    pub invoices: InvoiceSide,
    pub expenses: ExpenseSide,
    pub closed: ClosedSide,
    pub retainers: RetainersSide,
    pub fees: FeesSide,
    pub different: DifferentRows,
}

fn dec_round4(value: Dec4) -> Dec4 {
    value.round_to(4).unwrap_or(value)
}

fn currency_code(value: Option<&Value>, default_currency: &str) -> String {
    let text = text_value(value, true).unwrap_or_default();
    let text = if text.is_empty() {
        default_currency.to_owned()
    } else {
        text
    };
    text.chars().take(3).collect()
}

fn map_invoice_status(raw_state: &str, due_date: Date, today: Date) -> &'static str {
    match raw_state {
        "draft" => "draft",
        "paid" => "paid",
        "closed" => "cancelled",
        "open" => {
            if due_date < today {
                "overdue"
            } else {
                "sent"
            }
        }
        _ => "draft",
    }
}

fn report_invoice_state(status: &str) -> String {
    let state = status.trim().to_ascii_lowercase();
    if state == "sent" || state == "overdue" {
        "open".to_owned()
    } else {
        state
    }
}

fn invoice_dates(row: &Value, today: Date) -> (Date, Date) {
    let issue = safe_date(row.get("issue_date"));
    let due = safe_date(row.get("due_date"));
    let issue_date = issue.or(due).unwrap_or(today);
    let due_date = due.unwrap_or(issue_date);
    (issue_date, due_date)
}

fn safe_relative(value: &str) -> std::result::Result<PathBuf, String> {
    let normal = value.replace('\\', "/");
    let path = Path::new(&normal);
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            _ => return Err("path escapes export folder".to_owned()),
        }
    }
    if out.as_os_str().is_empty() {
        return Err("path is required".to_owned());
    }
    Ok(out)
}

fn resolve_export_file(folder: &Path, relative: &str) -> std::result::Result<PathBuf, String> {
    let clean = safe_relative(relative)?;
    let full = folder.join(&clean);
    if !full.is_file() {
        return Err(format!(
            "export file was not found: {}",
            relative.replace('\\', "/")
        ));
    }
    Ok(full)
}

// ---------------------------------------------------------------------------
// Money resources
// ---------------------------------------------------------------------------

fn read_resource(ctx: &Context, name: &str, expect_object: bool) -> Result<Value> {
    let meta = ctx.resources.get(name).and_then(Value::as_object);
    let empty = if expect_object { json!({}) } else { json!([]) };
    if meta
        .and_then(|m| m.get("available"))
        .and_then(Value::as_bool)
        == Some(false)
    {
        let reason = meta
            .and_then(|m| m.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("not available");
        return Err(Error::invalid(format!("__unavailable__:{name}:{reason}")));
    }
    let file_name = meta
        .and_then(|m| m.get("file"))
        .and_then(Value::as_str)
        .unwrap_or(name);
    let path = ctx.folder.join(file_name);
    if !path.exists() {
        if meta.is_some_and(|m| !m.is_empty()) {
            return Err(Error::invalid(format!(
                "Harvest resource file is missing: {}",
                path.display()
            )));
        }
        return Ok(empty);
    }
    let bytes = std::fs::read(&path).map_err(Error::internal)?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(Error::internal)?;
    if expect_object {
        if payload.is_object() {
            Ok(payload)
        } else {
            Err(Error::invalid(format!(
                "Harvest resource '{name}' must be a JSON object"
            )))
        }
    } else if payload.is_array() {
        Ok(payload)
    } else {
        Err(Error::invalid(format!(
            "Harvest resource '{name}' must be a JSON list"
        )))
    }
}

fn read_optional_resource(ctx: &mut Context, name: &str, expect_object: bool) -> Result<Value> {
    match read_resource(ctx, name, expect_object) {
        Ok(value) => Ok(value),
        Err(e) if e.message.starts_with("__unavailable__:") => {
            let rest = e.message.trim_start_matches("__unavailable__:");
            let (resource, reason) = rest.split_once(':').unwrap_or((name, "not available"));
            ctx.warnings.push(format!(
                "Harvest resource '{resource}' was not available: {reason}"
            ));
            Ok(if expect_object { json!({}) } else { json!([]) })
        }
        Err(e) => Err(e),
    }
}

fn read_money_resources(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let _ = tx;
    let company = read_optional_resource(ctx, "company", true)?;
    let categories = read_optional_resource(ctx, "expense_categories", false)?;
    let expenses = read_optional_resource(ctx, "expenses", false)?;
    let invoices = read_optional_resource(ctx, "invoices", false)?;
    let payments = read_optional_resource(ctx, "invoice_payments", false)?;
    ctx.approval_feature = bool_of(company.get("approval_feature"), false);
    let expense_rows = expenses.as_array().cloned().unwrap_or_default();
    let expense_objects: Vec<Value> = expense_rows
        .iter()
        .filter(|r| r.is_object())
        .cloned()
        .collect();
    ctx.money_raw = json!({
        "company": company,
        "expense_categories": categories.as_array().into_iter().flatten().filter(|r| r.is_object()).cloned().collect::<Vec<_>>(),
        "expenses": expense_objects,
        "invoices": invoices.as_array().into_iter().flatten().filter(|r| r.is_object()).cloned().collect::<Vec<_>>(),
        "invoice_payments": payments.as_array().into_iter().flatten().filter(|r| r.is_object()).cloned().collect::<Vec<_>>(),
    });
    // A missing invoice list while entries or expenses name bills gets one warning.
    let invoices_meta = ctx.resources.get("invoices").and_then(Value::as_object);
    if invoices_meta
        .and_then(|m| m.get("available"))
        .and_then(Value::as_bool)
        == Some(false)
    {
        let time_named = ctx
            .raw
            .get("time_entries")
            .is_some_and(|rows| rows.iter().any(|row| linked_id(row, "invoice").is_some()));
        let expense_named = ctx
            .money_raw
            .get("expenses")
            .and_then(Value::as_array)
            .is_some_and(|rows| rows.iter().any(|row| linked_id(row, "invoice").is_some()));
        if time_named || expense_named {
            ctx.warnings.push(
                "Harvest bills were not available, but time entries or expenses still name bills; those items were loaded without their bills."
                    .to_owned(),
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Project fees
// ---------------------------------------------------------------------------

fn fee_amount_missing(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        _ => false,
    }
}

fn valid_fee_amount(value: &Value) -> Option<Dec4> {
    let amount = dec_of(Some(value))?;
    let amount = amount.round_to(2).ok()?;
    let max = Dec4::parse("9999999999.99").ok()?;
    if amount.is_negative() || amount > max {
        return None;
    }
    Some(amount)
}

fn project_name(row: &Value, harvest_id: &str) -> String {
    let fallback = format!("Harvest Project {harvest_id}");
    let name: String = text_value(row.get("name"), true)
        .unwrap_or_else(|| fallback.clone())
        .chars()
        .take(200)
        .collect();
    let name = name.trim_end().to_owned();
    if name.is_empty() { fallback } else { name }
}

fn single_fee(row: &Value, harvest_id: &str, fee_date: Date) -> FeeCandidate {
    FeeCandidate {
        map_id: format!("{harvest_id}:single"),
        name: "Fixed fee".to_owned(),
        fee_date,
        raw_amount: row.get("fee").cloned().unwrap_or(Value::Null),
    }
}

fn fee_candidates(
    row: &Value,
    harvest_id: &str,
    name: &str,
    today: Date,
) -> (Vec<FeeCandidate>, Option<String>) {
    let schedule = text_value(row.get("fee_schedule"), true)
        .unwrap_or_default()
        .to_lowercase();
    let milestones = row.get("milestones").and_then(Value::as_array);
    let parts: Vec<(usize, &Value)> = milestones
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, part)| part.is_object())
        .map(|(i, part)| (i + 1, part))
        .collect();
    let fallback_date = safe_date(row.get("starts_on")).unwrap_or(today);
    if schedule == "single" {
        return (vec![single_fee(row, harvest_id, fallback_date)], None);
    }
    if matches!(schedule.as_str(), "monthly" | "milestone") || !parts.is_empty() {
        if parts.is_empty() {
            if schedule == "monthly" {
                return (
                    Vec::new(),
                    Some(format!(
                        "Project '{name}' has monthly fees in Harvest (fee_schedule 'monthly') but the export gives no monthly fee rows; no fees were made for it."
                    )),
                );
            }
            if schedule == "milestone" {
                return (
                    Vec::new(),
                    Some(format!(
                        "Project '{name}' has milestone fees in Harvest (fee_schedule 'milestone') but the export gives no milestone fee rows; no fees were made for it."
                    )),
                );
            }
            return (Vec::new(), Some(no_fee_warning(name)));
        }
        let label = if schedule == "monthly" {
            "monthly"
        } else {
            "milestone"
        };
        let name_prefix = if label == "monthly" {
            "Monthly fee"
        } else {
            "Milestone"
        };
        let mut candidates = Vec::new();
        for (position, part) in parts {
            let part_key = id_str(part.get("id")).unwrap_or_else(|| position.to_string());
            let raw_name = text_value(part.get("name"), true).unwrap_or_default();
            let name: String = if raw_name.is_empty() {
                format!("{name_prefix} {position}")
            } else {
                raw_name.chars().take(200).collect()
            };
            let name = name.trim_end().to_owned();
            let name = if name.is_empty() {
                format!("{name_prefix} {position}")
            } else {
                name
            };
            candidates.push(FeeCandidate {
                map_id: format!("{harvest_id}:{label}:{part_key}"),
                name,
                fee_date: safe_date(part.get("date")).unwrap_or(fallback_date),
                raw_amount: part.get("amount").cloned().unwrap_or(Value::Null),
            });
        }
        return (candidates, None);
    }
    if dec_of(row.get("fee")).is_some() {
        return (vec![single_fee(row, harvest_id, fallback_date)], None);
    }
    (Vec::new(), Some(no_fee_warning(name)))
}

fn no_fee_warning(name: &str) -> String {
    format!(
        "Project '{name}' is a fixed fee project in Harvest, but the export gives no fee or fee schedule; no fees were made for it."
    )
}

fn billed_project_harvest_ids(ctx: &Context) -> HashSet<String> {
    let mut billed = HashSet::new();
    for row in ctx
        .money_raw
        .get("invoices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for line in row
            .get("line_items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(project_id) = linked_id(line, "project") {
                billed.insert(project_id);
            }
        }
    }
    billed
}

fn load_project_fees(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let billed = billed_project_harvest_ids(ctx);
    let projects: Vec<Value> = ctx
        .raw
        .get("projects")
        .into_iter()
        .flatten()
        .filter(|r| r.is_object())
        .cloned()
        .collect();
    for row in &projects {
        if !bool_of(row.get("is_fixed_fee"), false) {
            continue;
        }
        let Some(harvest_id) = id_str(row.get("id")) else {
            continue;
        };
        let Some(project_id) = ctx.map_local("project", &harvest_id) else {
            continue;
        };
        let Some(is_fixed_fee): Option<bool> = tx
            .query_row(
                "SELECT is_fixed_fee FROM projects WHERE id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .optional()?
        else {
            continue;
        };
        let name = project_name(row, &harvest_id);
        if !is_fixed_fee {
            ctx.warnings.push(format!(
                "Project '{name}': fixed fee in Harvest but billed by the hour here, so its fees were not loaded."
            ));
            continue;
        }
        let (candidates, warning) = fee_candidates(row, &harvest_id, &name, ctx.today);
        if let Some(warning) = warning {
            ctx.warnings.push(warning);
        }
        for candidate in candidates {
            let existing = ctx.map_local("project_fee", &candidate.map_id);
            if let Some(local_fee) = existing {
                let found: bool = tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM project_fees WHERE id = ?1)",
                    [local_fee],
                    |r| r.get(0),
                )?;
                if found {
                    ctx.already_there.bump("fees");
                }
                continue;
            }
            let Some(amount) = valid_fee_amount(&candidate.raw_amount) else {
                if fee_amount_missing(&candidate.raw_amount) {
                    ctx.warnings.push(format!(
                        "Project '{name}': fee '{}' was not imported because no amount was given.",
                        candidate.name
                    ));
                } else {
                    ctx.skipped.bump("fees");
                    ctx.warnings.push(format!(
                        "Project '{name}': fee '{}' was not imported because its amount is not a valid non-negative amount.",
                        candidate.name
                    ));
                }
                continue;
            };
            let input = FeeInput {
                name: candidate.name.clone(),
                fee_date: candidate.fee_date.to_string(),
                amount: serde_json::to_value(amount)?,
            };
            let fee = twb_prices::fees::create(tx, project_id, &input, Some(ctx.admin_user_id))?;
            ctx.add_map(
                tx,
                "project_fee",
                &candidate.map_id,
                fee.id,
                Some(json!({
                    "project_harvest_id": harvest_id,
                    "name": candidate.name,
                    "fee_date": candidate.fee_date,
                    "amount": amount,
                })),
            )?;
            ctx.created.bump("fees");
        }
        if billed.contains(&harvest_id) {
            ctx.warnings.push(format!(
                "Project '{name}' is a fixed fee project with at least one bill in the Harvest export: no fee was marked as billed, so check which fees are already billed."
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Invoices and payments
// ---------------------------------------------------------------------------

fn choose_invoice_number(
    raw_number: &str,
    harvest_id: &str,
    used: &mut HashSet<String>,
) -> (String, Option<String>, bool) {
    let suffix = format!("-H{harvest_id}");
    let reserved = raw_number.to_uppercase().starts_with("DRAFT-");
    let fallback = raw_number.is_empty()
        || raw_number.chars().count() > 50
        || reserved
        || used.contains(raw_number);
    let (mut candidate, printed) = if fallback {
        let base = if reserved || raw_number.is_empty() {
            ""
        } else {
            raw_number
        };
        let max_base = 50usize.saturating_sub(suffix.len());
        let cut: String = base.chars().take(max_base).collect();
        let cut = cut.trim_end();
        let combined = format!("{cut}{suffix}");
        let combined: String = combined.chars().take(50).collect();
        let printed =
            (!raw_number.is_empty()).then(|| raw_number.chars().take(50).collect::<String>());
        (combined, printed)
    } else {
        (raw_number.to_owned(), None)
    };
    if used.contains(&candidate) {
        let mut number = 2;
        let original = candidate.clone();
        loop {
            let tail = format!("-{number}");
            let keep = 50usize.saturating_sub(tail.len());
            let cut: String = original.chars().take(keep).collect();
            candidate = format!("{cut}{tail}");
            if !used.contains(&candidate) {
                break;
            }
            number += 1;
        }
    }
    used.insert(candidate.clone());
    (candidate, printed, fallback)
}

fn invoice_number_warning(harvest_id: &str, raw_number: &str, stored: &str) -> String {
    if raw_number.is_empty() {
        format!("Harvest invoice {harvest_id}: invoice number is empty; stored as '{stored}'.")
    } else if raw_number.chars().count() > 50 {
        format!(
            "Harvest invoice {harvest_id}: invoice number is longer than 50 characters; stored as '{stored}'."
        )
    } else if raw_number.to_uppercase().starts_with("DRAFT-") {
        format!(
            "Harvest invoice {harvest_id}: invoice number starts with DRAFT-; stored as '{stored}'."
        )
    } else {
        format!(
            "Harvest invoice {harvest_id}: invoice number '{raw_number}' is already in use; stored as '{stored}'."
        )
    }
}

fn tax_reproduction_check(
    lines: &[Value],
    discount_amount: Dec4,
    tax1: Dec4,
    tax2: Dec4,
    harvest_tax_amount: Dec4,
    harvest_tax2_amount: Dec4,
) -> Result<(bool, bool)> {
    let mut line_sum = Dec4::ZERO;
    for line in lines {
        line_sum = line_sum.add(dec_or_zero(line.get("amount")))?;
    }
    let subtotal = line_sum.sub(discount_amount)?;
    let discount_ratio = if !discount_amount.is_zero() && !line_sum.is_zero() {
        subtotal.div_to(line_sum, 4)?
    } else {
        Dec4::from_int(1)?
    };
    let mut base1 = Dec4::ZERO;
    let mut base2 = Dec4::ZERO;
    let mut second_first_raw = Dec4::ZERO;
    for line in lines {
        let amount = dec_or_zero(line.get("amount")).mul_round(discount_ratio, 4)?;
        let taxed = bool_of(line.get("taxed"), false);
        let taxed2 = bool_of(line.get("taxed2"), false);
        if taxed {
            base1 = base1.add(amount)?;
        }
        if taxed2 {
            base2 = base2.add(amount)?;
            if taxed {
                second_first_raw = second_first_raw.add(amount.percent(tax1, 4)?)?;
            }
        }
    }
    let hundred = Dec4::from_int(100)?;
    let _ = hundred;
    let expected1 = base1.percent(tax1, 4)?.round_to(2)?;
    let expected2_simple = base2.percent(tax2, 4)?.round_to(2)?;
    let expected2_compound = base2.add(second_first_raw)?.percent(tax2, 4)?.round_to(2)?;
    let harvest_tax_amount = harvest_tax_amount.round_to(2)?;
    let harvest_tax2_amount = harvest_tax2_amount.round_to(2)?;
    let first_matches = expected1 == harvest_tax_amount;
    let simple_matches = expected2_simple == harvest_tax2_amount;
    let compound_matches = expected2_compound == harvest_tax2_amount;
    let compound = !simple_matches && compound_matches;
    let second_matches = if compound {
        compound_matches
    } else {
        simple_matches
    };
    Ok((!first_matches || !second_matches, compound))
}

fn invoice_notes(
    row: &Value,
    needs_tax_notes: bool,
    tax1: Dec4,
    tax_amount: Dec4,
    tax2: Dec4,
    tax2_amount: Dec4,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(original) = text_value(row.get("notes"), false) {
        parts.push(original);
    }
    if needs_tax_notes {
        let mut tax_parts = vec![format!(
            "Tax {}%: {}",
            tax1,
            tax_amount.round_to(2).unwrap_or(tax_amount)
        )];
        if row.get("tax2").is_some_and(|v| !v.is_null())
            || row.get("tax2_amount").is_some_and(|v| !v.is_null())
            || !tax2.is_zero()
        {
            tax_parts.push(format!(
                "Tax {}%: {}",
                tax2,
                tax2_amount.round_to(2).unwrap_or(tax2_amount)
            ));
        }
        parts.push(tax_parts.join("; "));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn no_reminder_policy_id(tx: &Tx) -> Result<i64> {
    let found: Option<(i64, bool, bool)> = tx
        .query_row(
            "SELECT id, active, is_default FROM reminder_policies WHERE name = ?1",
            [NO_REMINDER_POLICY_NAME],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((id, active, is_default)) = found {
        if !active || is_default {
            tx.execute(
                "UPDATE reminder_policies SET active = 1, is_default = 0, updated_at = ?1 WHERE id = ?2",
                params![tx.now(), id],
            )?;
        }
        return Ok(id);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO reminder_policies (name, active, is_default, created_at, updated_at)
         VALUES (?1, 1, 0, ?2, ?2)",
        params![NO_REMINDER_POLICY_NAME, now],
    )?;
    Ok(tx.last_insert_rowid())
}

fn invoice_pdf_data(ctx: &mut Context, harvest_id: &str) -> Option<Value> {
    let entry = ctx
        .files_index
        .get("invoice_pdfs")
        .and_then(Value::as_object)
        .and_then(|m| m.get(harvest_id))
        .and_then(Value::as_object)?;
    let relative = entry
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    match resolve_export_file(&ctx.folder, relative) {
        Err(reason) => {
            ctx.warnings.push(format!(
                "Harvest invoice {harvest_id}: saved PDF path was refused ({reason})."
            ));
            None
        }
        Ok(source) => {
            let is_pdf = source
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            if !is_pdf {
                ctx.warnings.push(format!(
                    "Harvest invoice {harvest_id}: saved PDF path is not a PDF file."
                ));
                return None;
            }
            Some(json!({"pdf_path": relative.replace('\\', "/")}))
        }
    }
}

fn load_invoices(tx: &Tx, ctx: &mut Context) -> Result<Vec<(String, Value, String, i64)>> {
    let mut used: HashSet<String> = HashSet::new();
    let mut q = tx.prepare("SELECT invoice_number FROM invoices")?;
    let rows = q.query_map([], |r| r.get::<_, String>(0))?;
    for row in rows {
        used.insert(row?);
    }
    drop(q);
    let mut loaded: Vec<(String, Value, String, i64)> = Vec::new();
    let mut policy_id: Option<i64> = None;
    let today = ctx.today;
    let tz = tx.office_zone()?;
    let now = tx.now();
    let invoices: Vec<Value> = ctx
        .money_raw
        .get("invoices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    for row in &invoices {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("invoices");
            ctx.warnings
                .push("Skipped a Harvest invoice without an id.".to_owned());
            continue;
        };
        if ctx
            .map
            .contains_key(&("invoice".to_owned(), harvest_id.clone()))
        {
            ctx.already_there.bump("invoices");
            continue;
        }
        let client_harvest_id = linked_id(row, "client");
        let client_id = client_harvest_id
            .as_deref()
            .and_then(|id| ctx.map_local("client", id));
        let Some(client_id) = client_id.filter(|id| {
            tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM clients WHERE id = ?1)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false)
        }) else {
            ctx.skipped.bump("invoices");
            ctx.warnings.push(format!(
                "Skipped Harvest invoice {harvest_id}: its client is not in the import."
            ));
            continue;
        };
        let client_name: String =
            tx.query_row("SELECT name FROM clients WHERE id = ?1", [client_id], |r| {
                r.get(0)
            })?;
        let client_address: Option<String> = tx
            .query_row(
                "SELECT address FROM clients WHERE id = ?1",
                [client_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        // The project of the first line that names one.
        let mut project_id: Option<i64> = None;
        for line in row
            .get("line_items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(project_harvest_id) = linked_id(line, "project")
                && let Some(local) = ctx.map_local("project", &project_harvest_id)
                && tx
                    .query_row(
                        "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
                        [local],
                        |r| r.get::<_, bool>(0),
                    )
                    .unwrap_or(false)
            {
                project_id = Some(local);
                break;
            }
        }
        let mut creator_id = ctx.admin_user_id;
        if let Some(creator_harvest_id) = ref_id(row.get("creator"))
            && let Some(local) = ctx.map_local("user", &creator_harvest_id)
            && tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1)",
                    [local],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(false)
        {
            creator_id = local;
        }
        let (issue_date, due_date) = invoice_dates(row, today);
        let period_start = safe_date(row.get("period_start"));
        let period_end = safe_date(row.get("period_end"));
        let raw_state = text_value(row.get("state"), true)
            .unwrap_or_default()
            .to_lowercase();
        let status = map_invoice_status(&raw_state, due_date, today);
        if !matches!(raw_state.as_str(), "draft" | "open" | "paid" | "closed") {
            ctx.warnings.push(format!(
                "Harvest invoice {harvest_id}: unknown state '{}'; loaded as draft.",
                raw_state
            ));
        }
        let raw_number = text_value(row.get("number"), true).unwrap_or_default();
        let (invoice_number, printed_number, used_fallback) =
            choose_invoice_number(&raw_number, &harvest_id, &mut used);
        if used_fallback {
            ctx.warnings.push(invoice_number_warning(
                &harvest_id,
                &raw_number,
                &invoice_number,
            ));
        }
        let tax1 = dec_round4(dec_or_zero(row.get("tax")));
        let has_tax2 = row.get("tax2").is_some_and(|v| !v.is_null())
            && text_value(row.get("tax2"), true).is_some();
        let tax2 = if has_tax2 {
            Some(dec_round4(dec_or_zero(row.get("tax2"))))
        } else {
            None
        };
        let tax_amount = dec_or_zero(row.get("tax_amount"));
        let tax2_amount = dec_or_zero(row.get("tax2_amount"));
        let discount_amount = dec_or_zero(row.get("discount_amount"));
        let discount_percent = dec_or_zero(row.get("discount"));
        let lines: Vec<Value> = row
            .get("line_items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|l| l.is_object())
            .cloned()
            .collect();
        let mut line_sum = Dec4::ZERO;
        for line in &lines {
            line_sum = line_sum.add(dec_or_zero(line.get("amount")))?;
        }
        let subtotal = line_sum.sub(discount_amount)?;
        let (needs_tax_notes, tax2_compound) = tax_reproduction_check(
            &lines,
            discount_amount,
            tax1,
            tax2.unwrap_or(Dec4::ZERO),
            tax_amount,
            tax2_amount,
        )?;
        let notes = invoice_notes(
            row,
            needs_tax_notes,
            tax1,
            tax_amount,
            tax2.unwrap_or(Dec4::ZERO),
            tax2_amount,
        );
        if needs_tax_notes {
            ctx.warnings.push(format!(
                "Harvest invoice {harvest_id}: the tax rates cannot reproduce the Harvest tax amount; the Harvest tax rates and amounts were kept in the invoice notes."
            ));
        }
        let buyer_record = format!("invoice {harvest_id}");
        let raw_buyer_ref = row
            .get("purchase_order")
            .and_then(|v| text_value(Some(v), true));
        let raw_buyer_value = raw_buyer_ref.as_ref().map(|s| Value::String(s.clone()));
        let (buyer_reference, buyer_ref_cut) = crate::load::fit_text(
            ctx,
            "buyer_reference",
            raw_buyer_value.as_ref(),
            200,
            false,
            &buyer_record,
        );
        let raw_currency = row.get("currency");
        let currency = currency_code(raw_currency, &ctx.default_currency);
        if text_value(raw_currency, true).is_none() {
            ctx.warnings.push(format!(
                "Harvest invoice {harvest_id}: no currency was given; used the app currency {currency}."
            ));
        }
        let total_amount = dec_or_zero(row.get("amount"));
        let metadata = json_facts(&json!({
            "harvest": {
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "state": row.get("state").cloned().unwrap_or(Value::Null),
                "subject": row.get("subject").cloned().unwrap_or(Value::Null),
                "tax": row.get("tax").cloned().unwrap_or(Value::Null),
                "tax_amount": row.get("tax_amount").cloned().unwrap_or(Value::Null),
                "tax2": row.get("tax2").cloned().unwrap_or(Value::Null),
                "tax2_amount": row.get("tax2_amount").cloned().unwrap_or(Value::Null),
                "discount": row.get("discount").cloned().unwrap_or(Value::Null),
                "sent_at": row.get("sent_at").cloned().unwrap_or(Value::Null),
                "paid_at": row.get("paid_at").cloned().unwrap_or(Value::Null),
                "closed_at": row.get("closed_at").cloned().unwrap_or(Value::Null),
                "retainer_id": retainer_id_value(row.get("retainer")),
                "estimate_id": retainer_id_value(row.get("estimate")),
            }
        }))
        .to_string();
        let created_at = Instant::from_local(
            issue_date,
            chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
            tz,
        )?;
        tx.execute(
            "INSERT INTO invoices (invoice_number, project_id, client_name, due_date, created_by, client_id,
                 client_address, buyer_reference, issue_date, notes, tax_rate, tax2_rate, tax2_compound,
                 tax2_amount, currency_code, discount_percent, discount_amount, subtotal, tax_amount,
                 total_amount, amount_paid, payment_status, status, period_start, period_end, printed_number,
                 created_at, updated_at, integration_metadata)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19,
                 ?20, 0, 'unpaid', ?21, ?22, ?23, ?24, ?25, ?25, ?26)",
            params![
                invoice_number,
                project_id,
                client_name,
                due_date,
                creator_id,
                client_id,
                client_address,
                buyer_reference,
                issue_date,
                notes,
                tax1,
                tax2,
                tax2_compound,
                tax2_amount,
                currency,
                discount_percent,
                discount_amount,
                subtotal,
                tax_amount,
                total_amount,
                status,
                period_start,
                period_end,
                printed_number,
                created_at,
                metadata
            ],
        )?;
        let invoice_id = tx.last_insert_rowid();
        for (position, line) in lines.iter().enumerate() {
            let quantity_value = line.get("quantity");
            let quantity = if quantity_value.is_none()
                || quantity_value.is_some_and(Value::is_null)
                || text_value(quantity_value, true).is_none()
            {
                Dec4::from_int(1)?
            } else {
                dec_or_zero(quantity_value)
            };
            let unit_price = dec_or_zero(line.get("unit_price"));
            let line_amount = dec_or_zero(line.get("amount"));
            let taxed = bool_of(line.get("taxed"), false);
            let taxed2 = bool_of(line.get("taxed2"), false);
            let line_tax_rate = if taxed { tax1 } else { Dec4::ZERO };
            let mut description = text_value(line.get("description"), false).unwrap_or_default();
            if quantity.round_to(2)? != quantity || unit_price.round_to(2)? != unit_price {
                description = format!("{description} ({quantity} x {unit_price})");
                ctx.warnings.push(format!(
                    "Harvest invoice {harvest_id} line {}: quantity/unit_price was rounded in Time Will Bill ({quantity} x {unit_price}).",
                    position + 1
                ));
            }
            tx.execute(
                "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount,
                     tax_rate, tax2_applies, position, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    invoice_id,
                    description,
                    quantity,
                    unit_price,
                    line_amount,
                    line_tax_rate,
                    taxed2,
                    position as i64,
                    now
                ],
            )?;
        }
        if status != "draft" {
            if policy_id.is_none() {
                policy_id = Some(no_reminder_policy_id(tx)?);
            }
            if let Some(policy) = policy_id {
                tx.execute(
                    "UPDATE invoices SET reminder_policy_id = ?1 WHERE id = ?2",
                    params![policy, invoice_id],
                )?;
            }
        }
        let mut map_data = invoice_pdf_data(ctx, &harvest_id).unwrap_or_else(|| json!({}));
        if buyer_ref_cut {
            map_data["buyer_reference"] = Value::String(raw_buyer_ref.unwrap_or_default());
        }
        let map_data_opt = match &map_data {
            Value::Object(obj) if obj.is_empty() => None,
            _ => Some(map_data),
        };
        ctx.add_map(tx, "invoice", &harvest_id, invoice_id, map_data_opt)?;
        ctx.created.bump("invoices");
        crate::load::log_created(
            tx,
            "invoice",
            invoice_id,
            &invoice_number,
            json!({"harvest_id": harvest_id.clone()}),
        )?;
        loaded.push((harvest_id, row.clone(), raw_state, invoice_id));
    }
    Ok(loaded)
}

fn retainer_id_value(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Object(map)) => map.get("id").cloned().unwrap_or(Value::Null),
        Some(Value::Null) | None => Value::Null,
        Some(Value::String(s)) if s.is_empty() => Value::Null,
        Some(other) => other.clone(),
    }
}

type PaymentsByInvoice = HashMap<i64, Vec<(Dec4, Option<Date>)>>;

fn load_payments(tx: &Tx, ctx: &mut Context) -> Result<PaymentsByInvoice> {
    let mut payments_by_invoice: HashMap<i64, Vec<(Dec4, Option<Date>)>> = HashMap::new();
    let payments: Vec<Value> = ctx
        .money_raw
        .get("invoice_payments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let now = tx.now();
    for row in &payments {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("payments");
            ctx.warnings
                .push("Skipped a Harvest payment without an id.".to_owned());
            continue;
        };
        if ctx
            .map
            .contains_key(&("invoice_payment".to_owned(), harvest_id.clone()))
        {
            ctx.already_there.bump("payments");
            continue;
        }
        let invoice_harvest_id = id_str(row.get("_invoice_id"));
        let invoice_id = invoice_harvest_id
            .as_deref()
            .and_then(|id| ctx.map_local("invoice", id));
        let Some(invoice_id) = invoice_id.filter(|id| {
            tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM invoices WHERE id = ?1)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap_or(false)
        }) else {
            ctx.skipped.bump("payments");
            ctx.warnings.push(format!(
                "Skipped Harvest payment {harvest_id}: its invoice is not in the import."
            ));
            continue;
        };
        let (invoice_payment_date, invoice_issue_date, invoice_currency): (
            Option<Date>,
            Date,
            String,
        ) = tx.query_row(
            "SELECT payment_date, issue_date, currency_code FROM invoices WHERE id = ?1",
            [invoice_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let amount = dec_or_zero(row.get("amount"));
        let payment_date = safe_date(row.get("paid_date"))
            .or_else(|| safe_date(row.get("paid_at")))
            .or(invoice_payment_date)
            .unwrap_or(invoice_issue_date);
        let gateway_name = row
            .get("payment_gateway")
            .filter(|g| g.is_object())
            .and_then(|g| g.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_lowercase();
        let method_source = if gateway_name.is_empty() {
            "other".to_owned()
        } else {
            gateway_name
        };
        let record = format!("payment {harvest_id}");
        let method_value = Value::String(method_source.clone());
        let (method, method_cut) =
            crate::load::fit_text(ctx, "method", Some(&method_value), 50, false, &record);
        let transaction_id = row
            .get("transaction_id")
            .and_then(|v| text_value(Some(v), true));
        let transaction_value = transaction_id.as_ref().map(|s| Value::String(s.clone()));
        let (reference, reference_cut) = crate::load::fit_text(
            ctx,
            "reference",
            transaction_value.as_ref(),
            100,
            false,
            &record,
        );
        let (gateway_transaction_id, gateway_cut) = crate::load::fit_text(
            ctx,
            "gateway_transaction_id",
            transaction_value.as_ref(),
            255,
            false,
            &record,
        );
        let mut payment_data = Map::new();
        if method_cut {
            payment_data.insert("method".to_owned(), Value::String(method_source));
        }
        if reference_cut {
            payment_data.insert(
                "reference".to_owned(),
                Value::String(transaction_id.clone().unwrap_or_default()),
            );
        }
        if gateway_cut {
            payment_data.insert(
                "gateway_transaction_id".to_owned(),
                Value::String(transaction_id.clone().unwrap_or_default()),
            );
        }
        let raw_currency = row.get("currency").filter(|v| !v.is_null()).cloned();
        let currency = if raw_currency
            .as_ref()
            .and_then(|v| text_value(Some(v), true))
            .is_some()
        {
            currency_code(raw_currency.as_ref(), &ctx.default_currency)
        } else {
            currency_code(
                Some(&Value::String(invoice_currency)),
                &ctx.default_currency,
            )
        };
        let notes = row.get("notes").and_then(|v| text_value(Some(v), true));
        tx.execute(
            "INSERT INTO payments (invoice_id, amount, currency, payment_date, method, reference, notes,
                 status, received_by, gateway_transaction_id, net_amount, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'completed', NULL, ?8, ?9, ?10, ?10)",
            params![
                invoice_id,
                amount,
                currency,
                payment_date,
                method.unwrap_or_else(|| "other".to_owned()),
                reference,
                notes,
                gateway_transaction_id,
                amount,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        payments_by_invoice
            .entry(invoice_id)
            .or_default()
            .push((amount, Some(payment_date)));
        let map_data = (!payment_data.is_empty()).then_some(Value::Object(payment_data));
        ctx.add_map(tx, "invoice_payment", &harvest_id, id, map_data)?;
        ctx.created.bump("payments");
        crate::load::log_created(
            tx,
            "payment",
            id,
            &harvest_id,
            json!({"invoice_id": invoice_id}),
        )?;
    }
    Ok(payments_by_invoice)
}

fn finalize_invoices(
    tx: &Tx,
    ctx: &mut Context,
    loaded: &[(String, Value, String, i64)],
    payments_by_invoice: &HashMap<i64, Vec<(Dec4, Option<Date>)>>,
) -> Result<()> {
    let mut invoice_ids: HashSet<i64> = loaded.iter().map(|(_, _, _, id)| *id).collect();
    for id in payments_by_invoice.keys() {
        invoice_ids.insert(*id);
    }
    for invoice_id in invoice_ids {
        let Some((total_amount, issue_date)): Option<(Dec4, Date)> = tx
            .query_row(
                "SELECT total_amount, issue_date FROM invoices WHERE id = ?1",
                [invoice_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        else {
            continue;
        };
        let mut payments: Vec<(Dec4, Option<Date>)> = Vec::new();
        let mut q =
            tx.prepare("SELECT amount, payment_date FROM payments WHERE invoice_id = ?1")?;
        let rows = q.query_map([invoice_id], |r| {
            Ok((r.get::<_, Dec4>(0)?, r.get::<_, Option<Date>>(1)?))
        })?;
        for row in rows {
            payments.push(row?);
        }
        drop(q);
        let mut paid_total = Dec4::sum(payments.iter().map(|(a, _)| *a))?;
        let loaded_row = loaded.iter().find(|(_, _, _, id)| *id == invoice_id);
        if let Some((harvest_id, _raw, raw_state, _)) = loaded_row
            && raw_state == "paid"
            && payments.is_empty()
        {
            paid_total = total_amount;
            ctx.warnings.push(format!(
                "Harvest invoice {harvest_id} is paid but has no payment rows; amount_paid was set to the invoice total."
            ));
        }
        let payment_status = twb_bills_payment_status(paid_total, total_amount);
        let paid_date = loaded_row
            .and_then(|(_, raw, _, _)| {
                safe_date(raw.get("paid_date")).or_else(|| safe_date(raw.get("paid_at")))
            })
            .or_else(|| payments.iter().filter_map(|(_, d)| *d).max());
        if let Some(date) = paid_date {
            tx.execute(
                "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, payment_date = ?3, updated_at = ?4 WHERE id = ?5",
                params![paid_total, payment_status, date, tx.now(), invoice_id],
            )?;
        } else {
            tx.execute(
                "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, updated_at = ?3 WHERE id = ?4",
                params![paid_total, payment_status, tx.now(), invoice_id],
            )?;
            let _ = issue_date;
        }
    }
    Ok(())
}

fn twb_bills_payment_status(paid: Dec4, total: Dec4) -> &'static str {
    if paid.is_zero() {
        "unpaid"
    } else if paid > total {
        "overpaid"
    } else if paid == total {
        "fully_paid"
    } else {
        "partially_paid"
    }
}

// ---------------------------------------------------------------------------
// Expenses through the expenses area
// ---------------------------------------------------------------------------

fn apply_counts(hl: &eh::HarvestLoad, ctx: &mut Context) {
    let set = |kind: &str, _value: i64| -> (i64, i64, i64) {
        (
            hl.created.get(kind).copied().unwrap_or(0),
            hl.already_there.get(kind).copied().unwrap_or(0),
            hl.skipped.get(kind).copied().unwrap_or(0),
        )
    };
    fn write(kind: &str, created: i64, already: i64, skipped: i64, ctx: &mut Context) {
        let assign = |counts: &mut KindCounts, value: i64| match kind {
            "users" => counts.users = value,
            "clients" => counts.clients = value,
            "contacts" => counts.contacts = value,
            "projects" => counts.projects = value,
            "tasks" => counts.tasks = value,
            "rates" => counts.rates = value,
            "time_entries" => counts.time_entries = value,
            "expense_categories" => counts.expense_categories = value,
            "expenses" => counts.expenses = value,
            "invoices" => counts.invoices = value,
            "payments" => counts.payments = value,
            "fees" => counts.fees = value,
            _ => {}
        };
        assign(&mut ctx.created, created);
        assign(&mut ctx.already_there, already);
        assign(&mut ctx.skipped, skipped);
    }
    for kind in crate::report::REPORT_KINDS {
        let (c, a, s) = set(kind, 0);
        write(kind, c, a, s, ctx);
    }
}

fn run_expenses(tx: &Tx, ctx: &mut Context, copied: &[CopiedReceipt]) -> Result<()> {
    let categories: Vec<Value> = ctx
        .raw
        .get("expense_categories")
        .cloned()
        .unwrap_or_default();
    let categories: Vec<Value> = ctx
        .money_raw
        .get("expense_categories")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or(categories);
    let expenses: Vec<Value> = ctx
        .money_raw
        .get("expenses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut existing_categories = eh::categories_by_name(tx)?;
    let mut load = eh::HarvestLoad {
        admin_user_id: ctx.admin_user_id,
        approval_feature: ctx.approval_feature,
        default_currency: ctx.default_currency.clone(),
        export_folder: ctx.folder.clone(),
        map: ctx
            .map
            .iter()
            .filter_map(|((kind, hid), row)| {
                row.local_id.map(|id| ((kind.clone(), hid.clone()), id))
            })
            .collect(),
        map_data: ctx
            .map
            .iter()
            .filter_map(|((kind, hid), row)| {
                row.data
                    .as_ref()
                    .map(|d| ((kind.clone(), hid.clone()), d.clone()))
            })
            .collect(),
        files_index: ctx.files_index.clone(),
        created: ctx.created.clone().to_map(),
        already_there: ctx.already_there.clone().to_map(),
        skipped: ctx.skipped.clone().to_map(),
        warnings: std::mem::take(&mut ctx.warnings),
        receipt_copy_tasks: Vec::new(),
        receipt_missing_ids: Vec::new(),
    };
    eh::load_expense_categories(tx, &mut load, &categories, &mut existing_categories)?;
    eh::load_expenses(tx, &mut load, &expenses, &mut existing_categories)?;
    // New map rows for categories and expenses.
    let mut additions: Vec<(String, String, i64, Option<Value>)> = Vec::new();
    for ((kind, hid), local_id) in &load.map {
        if !ctx.map.contains_key(&(kind.clone(), hid.clone())) {
            let data = if kind == "expense_category" {
                categories
                    .iter()
                    .find(|row| id_str(row.get("id")).as_deref() == Some(hid.as_str()))
                    .map(|row| json!({"unit_price": row.get("unit_price")}))
            } else {
                load.map_data.get(&(kind.clone(), hid.clone())).cloned()
            };
            additions.push((kind.clone(), hid.clone(), *local_id, data));
        }
    }
    ctx.warnings = std::mem::take(&mut load.warnings);
    ctx.receipt_copy_tasks.append(&mut load.receipt_copy_tasks);
    ctx.receipt_missing_ids
        .append(&mut load.receipt_missing_ids);
    // Attach the receipts copied before this transaction.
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
    let snapshot = load;
    apply_counts(&snapshot, ctx);
    for (kind, hid, local_id, data) in additions {
        ctx.add_map(tx, &kind, &hid, local_id, data)?;
    }
    Ok(())
}

trait CountsMap {
    fn to_map(&self) -> BTreeMap<&'static str, i64>;
}
impl CountsMap for KindCounts {
    fn to_map(&self) -> BTreeMap<&'static str, i64> {
        let mut map = BTreeMap::new();
        for kind in crate::report::REPORT_KINDS {
            map.insert(kind, self.get(kind));
        }
        map
    }
}

// ---------------------------------------------------------------------------
// Money report
// ---------------------------------------------------------------------------

fn add_invoice_totals(
    groups: &mut InvoiceGroups,
    currency: &str,
    state: &str,
    total: Dec4,
    tax: Dec4,
    paid: Dec4,
    owed: Dec4,
) -> Result<()> {
    let bucket = groups
        .entry(currency.to_owned())
        .or_default()
        .entry(state.to_owned())
        .or_insert(InvoiceTotals {
            count: 0,
            total: Dec4::ZERO,
            tax: Dec4::ZERO,
            paid: Dec4::ZERO,
            owed: Dec4::ZERO,
        });
    bucket.count += 1;
    bucket.total = bucket.total.add(total)?;
    bucket.tax = bucket.tax.add(tax)?;
    bucket.paid = bucket.paid.add(paid)?;
    bucket.owed = bucket.owed.add(owed)?;
    Ok(())
}

fn add_expense_totals(
    groups: &mut BTreeMap<String, twb_expenses::invoice::ExpenseTotals>,
    currency: &str,
    amount: Dec4,
) -> Result<()> {
    twb_expenses::invoice::add_expense_totals(groups, currency, amount)
}

fn expense_groups_from(
    groups: &BTreeMap<String, twb_expenses::invoice::ExpenseTotals>,
) -> ExpenseGroups {
    groups
        .iter()
        .map(|(currency, bucket)| {
            (
                currency.clone(),
                CountTotal {
                    count: bucket.count,
                    total: bucket.total,
                },
            )
        })
        .collect()
}

fn count_total(groups: &ExpenseGroups) -> CountTotal {
    CountTotal {
        count: groups.values().map(|b| b.count).sum(),
        total: Dec4::sum(groups.values().map(|b| b.total)).unwrap_or(Dec4::ZERO),
    }
}

fn sorted_invoice_groups(mut groups: InvoiceGroups) -> InvoiceGroups {
    for states in groups.values_mut() {
        let mut sorted: BTreeMap<String, InvoiceTotals> = BTreeMap::new();
        let keys: Vec<String> = states.keys().cloned().collect();
        for key in keys {
            if let Some(value) = states.remove(&key) {
                sorted.insert(key, value);
            }
        }
        *states = sorted;
    }
    groups
}

pub fn build_money_report(
    tx: &Tx,
    ctx: &mut Context,
    _copied: &[CopiedReceipt],
) -> Result<MoneyParts> {
    let raw_invoices: Vec<Value> = ctx
        .money_raw
        .get("invoices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let raw_payments: Vec<Value> = ctx
        .money_raw
        .get("invoice_payments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let raw_expenses: Vec<Value> = ctx
        .money_raw
        .get("expenses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let today = ctx.today;
    let default_currency = ctx.default_currency.clone();

    let mut payments_by_invoice: HashMap<String, Vec<Value>> = HashMap::new();
    for row in &raw_payments {
        if let Some(hid) = id_str(row.get("_invoice_id")) {
            payments_by_invoice
                .entry(hid)
                .or_default()
                .push(row.clone());
        }
    }
    let mut file_invoices: InvoiceGroups = BTreeMap::new();
    let mut file_invoice_checks: BTreeMap<String, InvoiceCheck> = BTreeMap::new();
    let mut file_closed = ClosedBills {
        count: 0,
        owed: Dec4::ZERO,
    };
    for (index, row) in raw_invoices.iter().enumerate() {
        let harvest_id =
            id_str(row.get("id")).unwrap_or_else(|| format!("__missing_invoice_{index}"));
        let raw_state = text_value(row.get("state"), true)
            .unwrap_or_default()
            .to_lowercase();
        let (_, due_date) = invoice_dates(row, today);
        let state = report_invoice_state(map_invoice_status(&raw_state, due_date, today));
        let total = dec_or_zero(row.get("amount"));
        let tax = dec_or_zero(row.get("tax_amount")).add(dec_or_zero(row.get("tax2_amount")))?;
        let payments = payments_by_invoice
            .get(&harvest_id)
            .cloned()
            .unwrap_or_default();
        let mut paid = Dec4::ZERO;
        for payment in &payments {
            paid = paid.add(dec_or_zero(payment.get("amount")))?;
        }
        if raw_state == "paid" && payments.is_empty() {
            paid = total;
        }
        let owed = if raw_state == "closed" {
            total.sub(paid)?
        } else {
            dec_of(row.get("due_amount")).unwrap_or(total.sub(paid)?)
        };
        let currency = currency_code(row.get("currency"), &default_currency);
        add_invoice_totals(
            &mut file_invoices,
            &currency,
            &state,
            total,
            tax,
            paid,
            owed,
        )?;
        file_invoice_checks.insert(
            harvest_id.clone(),
            InvoiceCheck {
                currency,
                state: state.clone(),
                total,
                tax,
                paid,
                owed,
            },
        );
        if raw_state == "closed" {
            file_closed.count += 1;
            file_closed.owed = file_closed.owed.add(total.sub(paid)?)?;
        }
    }
    let mut file_expenses_totals: BTreeMap<String, twb_expenses::invoice::ExpenseTotals> =
        BTreeMap::new();
    let mut file_expense_checks: BTreeMap<String, ExpenseCheck> = BTreeMap::new();
    let mut file_uninvoiced_totals: BTreeMap<String, twb_expenses::invoice::ExpenseTotals> =
        BTreeMap::new();
    for (index, row) in raw_expenses.iter().enumerate() {
        let harvest_id =
            id_str(row.get("id")).unwrap_or_else(|| format!("__missing_expense_{index}"));
        let project_currency = linked_id(row, "project")
            .and_then(|hid| ctx.map_data("project", &hid))
            .and_then(|d| d.get("currency"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let client_currency = linked_id(row, "client")
            .and_then(|hid| ctx.map_data("client", &hid))
            .and_then(|d| d.get("currency"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let currency = twb_expenses::invoice::raw_expense_currency(
            project_currency.as_deref(),
            client_currency.as_deref(),
            &default_currency,
        );
        let amount = dec_or_zero(row.get("total_cost"));
        let uninvoiced_billable =
            bool_of(row.get("billable"), false) && !bool_of(row.get("is_billed"), false);
        add_expense_totals(&mut file_expenses_totals, &currency, amount)?;
        file_expense_checks.insert(
            harvest_id.clone(),
            ExpenseCheck {
                currency: currency.clone(),
                amount,
                uninvoiced_billable,
            },
        );
        if uninvoiced_billable {
            add_expense_totals(&mut file_uninvoiced_totals, &currency, amount)?;
        }
    }

    // Database invoices.
    let invoice_map = local_ids(ctx, "invoice");
    let mut db_invoices: HashMap<i64, DbInvoice> = HashMap::new();
    let mut ids: Vec<i64> = invoice_map.values().copied().collect();
    ids.sort();
    ids.dedup();
    for chunk in ids.chunks(500) {
        let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT id, total_amount, tax_amount, tax2_amount, amount_paid, late_fee_amount, currency_code,
                 status, invoice_number FROM invoices WHERE id IN ({placeholders})"
        );
        let mut q = tx.prepare(&sql)?;
        let rows = q.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            Ok(DbInvoice {
                id: r.get(0)?,
                total_amount: r.get(1)?,
                tax_amount: r.get(2)?,
                tax2_amount: r.get(3)?,
                amount_paid: r.get(4)?,
                late_fee_amount: r.get(5)?,
                currency_code: r.get(6)?,
                status: r.get(7)?,
                invoice_number: r.get(8)?,
            })
        })?;
        for row in rows {
            let invoice = row?;
            db_invoices.insert(invoice.id, invoice);
        }
    }
    let mut credits_by_invoice: HashMap<i64, Dec4> = HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT invoice_id, coalesce(amount, 0) FROM credit_notes WHERE invoice_id IN ({placeholders})"
        );
        let mut q = tx.prepare(&sql)?;
        let rows = q.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Dec4>(1)?))
        })?;
        for row in rows {
            let (invoice_id, amount) = row?;
            let current = credits_by_invoice
                .get(&invoice_id)
                .copied()
                .unwrap_or(Dec4::ZERO);
            credits_by_invoice.insert(invoice_id, current.add(amount)?);
        }
    }
    let mut database_invoices: InvoiceGroups = BTreeMap::new();
    let mut database_invoice_checks: BTreeMap<String, InvoiceCheck> = BTreeMap::new();
    let mut database_closed = ClosedBills {
        count: 0,
        owed: Dec4::ZERO,
    };
    let mut invoice_numbers: HashMap<i64, String> = HashMap::new();
    let mut invoice_by_harvest: HashMap<String, String> = HashMap::new();
    for (harvest_id, local_id) in &invoice_map {
        let Some(invoice) = db_invoices.get(local_id) else {
            continue;
        };
        if let Some(number) = &invoice.invoice_number {
            invoice_numbers.insert(invoice.id, number.clone());
            invoice_by_harvest.insert(harvest_id.clone(), number.clone());
        }
        let total = invoice.total_amount;
        let tax = invoice.tax_amount.add(invoice.tax2_amount)?;
        let paid = invoice.amount_paid;
        let owed = total.add(invoice.late_fee_amount)?.sub(paid)?.sub(
            credits_by_invoice
                .get(&invoice.id)
                .copied()
                .unwrap_or(Dec4::ZERO),
        )?;
        let currency = currency_code(
            Some(&Value::String(invoice.currency_code.clone())),
            &default_currency,
        );
        let state = report_invoice_state(&invoice.status);
        add_invoice_totals(
            &mut database_invoices,
            &currency,
            &state,
            total,
            tax,
            paid,
            owed,
        )?;
        database_invoice_checks.insert(
            harvest_id.clone(),
            InvoiceCheck {
                currency,
                state: state.clone(),
                total,
                tax,
                paid,
                owed,
            },
        );
        if state == "cancelled" {
            database_closed.count += 1;
            database_closed.owed = database_closed.owed.add(owed)?;
        }
    }
    // Database expenses.
    let expense_map = local_ids(ctx, "expense");
    let mut db_expenses: HashMap<i64, DbExpense> = HashMap::new();
    let mut expense_ids: Vec<i64> = expense_map.values().copied().collect();
    expense_ids.sort();
    expense_ids.dedup();
    for chunk in expense_ids.chunks(500) {
        let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT id, amount, currency_code, billable, invoiced, invoice_id, status FROM expenses WHERE id IN ({placeholders})"
        );
        let mut q = tx.prepare(&sql)?;
        let rows = q.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            Ok(DbExpense {
                id: r.get(0)?,
                amount: r.get(1)?,
                currency_code: r.get(2)?,
                billable: r.get(3)?,
                invoiced: r.get(4)?,
                invoice_id: r.get(5)?,
                status: r.get(6)?,
            })
        })?;
        for row in rows {
            let expense = row?;
            db_expenses.insert(expense.id, expense);
        }
    }
    let mut database_expenses_totals: BTreeMap<String, twb_expenses::invoice::ExpenseTotals> =
        BTreeMap::new();
    let mut database_expense_checks: BTreeMap<String, ExpenseCheck> = BTreeMap::new();
    let mut database_uninvoiced_totals: BTreeMap<String, twb_expenses::invoice::ExpenseTotals> =
        BTreeMap::new();
    let mut expense_invoice_ids: HashMap<String, i64> = HashMap::new();
    for (harvest_id, local_id) in &expense_map {
        let Some(expense) = db_expenses.get(local_id) else {
            continue;
        };
        let currency = currency_code(
            Some(&Value::String(expense.currency_code.clone())),
            &default_currency,
        );
        let amount = expense.amount;
        let uninvoiced_billable = expense.billable
            && !expense.invoiced
            && expense.invoice_id.is_none()
            && expense.status != "rejected";
        add_expense_totals(&mut database_expenses_totals, &currency, amount)?;
        database_expense_checks.insert(
            harvest_id.clone(),
            ExpenseCheck {
                currency: currency.clone(),
                amount,
                uninvoiced_billable,
            },
        );
        if uninvoiced_billable {
            add_expense_totals(&mut database_uninvoiced_totals, &currency, amount)?;
        }
        if let Some(invoice_id) = expense.invoice_id {
            expense_invoice_ids.insert(harvest_id.clone(), invoice_id);
        }
    }
    let file_invoices = sorted_invoice_groups(file_invoices);
    let database_invoices = sorted_invoice_groups(database_invoices);
    let invoices_ok =
        file_invoices == database_invoices && file_invoice_checks == database_invoice_checks;
    let file_expenses = expense_groups_from(&file_expenses_totals);
    let database_expenses = expense_groups_from(&database_expenses_totals);
    let file_uninvoiced = expense_groups_from(&file_uninvoiced_totals);
    let database_uninvoiced = expense_groups_from(&database_uninvoiced_totals);
    let file_uninvoiced_flags: BTreeMap<String, bool> = file_expense_checks
        .iter()
        .map(|(k, v)| (k.clone(), v.uninvoiced_billable))
        .collect();
    let database_uninvoiced_flags: BTreeMap<String, bool> = database_expense_checks
        .iter()
        .map(|(k, v)| (k.clone(), v.uninvoiced_billable))
        .collect();
    let uninvoiced_ok = file_uninvoiced == database_uninvoiced
        && file_uninvoiced_flags == database_uninvoiced_flags;
    let expenses_ok =
        file_expenses == database_expenses && file_expense_checks == database_expense_checks;
    let closed_ok = file_closed == database_closed;

    // Fees.
    let mut expected_fees: HashMap<String, (FeeCandidate, Dec4)> = HashMap::new();
    let projects: Vec<Value> = ctx
        .raw
        .get("projects")
        .into_iter()
        .flatten()
        .filter(|r| r.is_object())
        .cloned()
        .collect();
    for row in &projects {
        if !bool_of(row.get("is_fixed_fee"), false) {
            continue;
        }
        let Some(harvest_id) = id_str(row.get("id")) else {
            continue;
        };
        let Some(project_id) = ctx.map_local("project", &harvest_id) else {
            continue;
        };
        let is_fixed: Option<bool> = tx
            .query_row(
                "SELECT is_fixed_fee FROM projects WHERE id = ?1",
                [project_id],
                |r| r.get(0),
            )
            .optional()?;
        if is_fixed != Some(true) {
            continue;
        }
        let name = project_name(row, &harvest_id);
        let (candidates, _) = fee_candidates(row, &harvest_id, &name, today);
        for candidate in candidates {
            let Some(amount) = valid_fee_amount(&candidate.raw_amount) else {
                continue;
            };
            if let Some(local_fee_id) = ctx.map_local("project_fee", &candidate.map_id) {
                let found: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM project_fees WHERE id = ?1",
                        [local_fee_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if found.is_none() {
                    ctx.warnings.push(format!(
                        "Project '{name}': fee '{}' was loaded before and was deleted in the app; it was not made again and is not counted.",
                        candidate.name
                    ));
                    continue;
                }
            }
            expected_fees.insert(candidate.map_id.clone(), (candidate, amount));
        }
    }
    let file_fee_total = Dec4::sum(expected_fees.values().map(|(_, a)| *a))?;
    let mut database_fee_count = 0i64;
    let mut database_fee_total = Dec4::ZERO;
    let mut database_unbilled = 0i64;
    for map_id in expected_fees.keys() {
        let Some(local_fee_id) = ctx.map_local("project_fee", map_id) else {
            continue;
        };
        let fee: Option<(Dec4, Option<i64>)> = tx
            .query_row(
                "SELECT amount, invoice_item_id FROM project_fees WHERE id = ?1",
                [local_fee_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((amount, invoice_item)) = fee {
            database_fee_count += 1;
            database_fee_total = database_fee_total.add(amount)?;
            if invoice_item.is_none() {
                database_unbilled += 1;
            }
        }
    }
    let fees_ok = database_fee_count == expected_fees.len() as i64;

    let retainer_count = raw_invoices
        .iter()
        .filter(|row| !matches!(retainer_id_value(row.get("retainer")), Value::Null))
        .count() as i64;

    // Differences.
    let mut different_invoices = Vec::new();
    let raw_by_invoice: HashMap<String, &Value> = raw_invoices
        .iter()
        .enumerate()
        .map(|(i, row)| {
            (
                id_str(row.get("id")).unwrap_or_else(|| format!("__missing_invoice_{i}")),
                row,
            )
        })
        .collect();
    let mut all_invoice_keys: Vec<String> = file_invoice_checks
        .keys()
        .chain(database_invoice_checks.keys())
        .cloned()
        .collect();
    all_invoice_keys.sort();
    all_invoice_keys.dedup();
    for harvest_id in all_invoice_keys {
        let raw = raw_by_invoice.get(&harvest_id).copied();
        let mut bill_number = raw.and_then(|r| text_value(r.get("number"), true));
        if bill_number.is_none() {
            bill_number = ctx
                .map_local("invoice", &harvest_id)
                .and_then(|id| invoice_numbers.get(&id).cloned());
        }
        let file_check = file_invoice_checks.get(&harvest_id);
        let stored_check = database_invoice_checks.get(&harvest_id);
        match (file_check, stored_check) {
            (None, Some(stored)) => different_invoices.push(DifferenceRow {
                kind: "invoice".to_owned(),
                harvest_id,
                bill_number,
                field: "missing".to_owned(),
                harvest_value: Value::Null,
                stored_value: serde_json::to_value(stored.total).unwrap_or(Value::Null),
            }),
            (Some(file), None) => different_invoices.push(DifferenceRow {
                kind: "invoice".to_owned(),
                harvest_id,
                bill_number,
                field: "missing".to_owned(),
                harvest_value: serde_json::to_value(file.total).unwrap_or(Value::Null),
                stored_value: Value::Null,
            }),
            (Some(file), Some(stored)) => {
                for (field, a, b) in [
                    (
                        "currency",
                        Value::String(file.currency.clone()),
                        Value::String(stored.currency.clone()),
                    ),
                    (
                        "state",
                        Value::String(file.state.clone()),
                        Value::String(stored.state.clone()),
                    ),
                    (
                        "total",
                        serde_json::to_value(file.total).unwrap_or(Value::Null),
                        serde_json::to_value(stored.total).unwrap_or(Value::Null),
                    ),
                    (
                        "tax",
                        serde_json::to_value(file.tax).unwrap_or(Value::Null),
                        serde_json::to_value(stored.tax).unwrap_or(Value::Null),
                    ),
                    (
                        "paid",
                        serde_json::to_value(file.paid).unwrap_or(Value::Null),
                        serde_json::to_value(stored.paid).unwrap_or(Value::Null),
                    ),
                    (
                        "owed",
                        serde_json::to_value(file.owed).unwrap_or(Value::Null),
                        serde_json::to_value(stored.owed).unwrap_or(Value::Null),
                    ),
                ] {
                    if a != b {
                        different_invoices.push(DifferenceRow {
                            kind: "invoice".to_owned(),
                            harvest_id: harvest_id.clone(),
                            bill_number: bill_number.clone(),
                            field: field.to_owned(),
                            harvest_value: a,
                            stored_value: b,
                        });
                    }
                }
            }
            (None, None) => {}
        }
    }
    let different_expense_diffs = eh::different_expense_rows(
        &raw_expenses,
        &file_expense_checks,
        &database_expense_checks,
        &expense_invoice_ids,
        &invoice_numbers,
        &invoice_by_harvest,
    );
    let different_expenses: Vec<DifferenceRow> = different_expense_diffs
        .into_iter()
        .map(|row| DifferenceRow {
            kind: "expense".to_owned(),
            harvest_id: row.harvest_id,
            bill_number: row.bill_number,
            field: row.field,
            harvest_value: row.harvest_value,
            stored_value: row.stored_value,
        })
        .collect();

    let file_count_total = count_total(&file_uninvoiced);
    let database_count_total = count_total(&database_uninvoiced);
    let ok = invoices_ok && closed_ok && expenses_ok && uninvoiced_ok && fees_ok;
    Ok(MoneyParts {
        ok,
        invoices: InvoiceSide {
            file: file_invoices,
            database: database_invoices,
            ok: invoices_ok,
        },
        expenses: ExpenseSide {
            file: file_expenses,
            database: database_expenses,
            ok: expenses_ok,
            uninvoiced_billable: UninvoicedExpenses {
                file: file_count_total,
                database: database_count_total,
                by_currency: BTreeMap::from([
                    ("file".to_owned(), file_uninvoiced),
                    ("database".to_owned(), database_uninvoiced),
                ]),
                ok: uninvoiced_ok,
            },
        },
        closed: ClosedSide {
            file: file_closed,
            database: database_closed,
            ok: closed_ok,
        },
        retainers: RetainersSide {
            count: retainer_count,
            note: "Retainer balances must be entered by hand.".to_owned(),
        },
        fees: FeesSide {
            file: FeeSide {
                count: expected_fees.len() as i64,
                total: file_fee_total,
                unbilled: None,
            },
            database: FeeSide {
                count: database_fee_count,
                total: database_fee_total,
                unbilled: Some(database_unbilled),
            },
            ok: fees_ok,
        },
        different: DifferentRows {
            invoices: different_invoices,
            expenses: different_expenses,
        },
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InvoiceCheck {
    currency: String,
    state: String,
    total: Dec4,
    tax: Dec4,
    paid: Dec4,
    owed: Dec4,
}

struct DbInvoice {
    id: i64,
    total_amount: Dec4,
    tax_amount: Dec4,
    tax2_amount: Dec4,
    amount_paid: Dec4,
    late_fee_amount: Dec4,
    currency_code: String,
    status: String,
    invoice_number: Option<String>,
}

struct DbExpense {
    id: i64,
    amount: Dec4,
    currency_code: String,
    billable: bool,
    invoiced: bool,
    invoice_id: Option<i64>,
    status: String,
}

pub fn run_money_steps(tx: &Tx, ctx: &mut Context, copied: &[CopiedReceipt]) -> Result<()> {
    read_money_resources(tx, ctx)?;
    load_project_fees(tx, ctx)?;
    let loaded = load_invoices(tx, ctx)?;
    let payments_by_invoice = load_payments(tx, ctx)?;
    finalize_invoices(tx, ctx, &loaded, &payments_by_invoice)?;
    run_expenses(tx, ctx, copied)?;
    Ok(())
}
