//! Whole bills: made from unbilled work, copied, corrected (cancel and make again), and the changes
//! of many bills at once.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{Change, Date, Dec4, Error, Reader, Result, Tx, User};
use twb_entities::numbering;

use crate::create::{self, NewBill, create_bill};
use crate::hours::{self, Reach};
use crate::math::Status;
use crate::status::{self, StatusChange};
use crate::store::{self, Invoice};
use crate::{calc, draft};

/// The first step of a new bill: a client, the projects, the period and what goes on it.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct FromWork {
    pub client_id: i64,
    /// Empty: every project of the client (and the hours logged on the client itself).
    pub project_ids: Vec<i64>,
    /// The project named on the bill. Empty: the first selected one.
    pub primary_project_id: Option<i64>,
    /// Only the hours logged on the client itself, on a bill that names no project.
    pub no_project: bool,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub issue_date: Option<Date>,
    pub due_date: Option<Date>,
    pub currency_code: Option<String>,
    /// Left out: every unbilled hour of the choice.
    pub time_entry_ids: Option<Vec<i64>>,
    pub cost_ids: Option<Vec<i64>>,
    pub fee_ids: Option<Vec<i64>>,
    pub expense_ids: Option<Vec<i64>>,
    pub good_ids: Option<Vec<i64>>,
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
    pub costs_layout: Option<String>,
    pub billing_entity_id: Option<i64>,
    pub payment_account_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    pub invoice_number: Option<String>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub tax_rate: Option<Dec4>,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub buyer_reference: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Made {
    pub invoice: Invoice,
    pub warnings: Vec<String>,
}

fn projects_of(r: &Reader, user: &User, choice: &FromWork) -> Result<Vec<i64>> {
    if choice.no_project {
        return Ok(Vec::new());
    }
    let all = hours::client_project_ids(r, user, choice.client_id)?;
    if choice.project_ids.is_empty() {
        return Ok(all);
    }
    for id in &choice.project_ids {
        if !all.contains(id) {
            return Err(Error::field("project_ids", "Invalid project"));
        }
    }
    Ok(choice.project_ids.clone())
}

/// The unbilled hours of the choice, for the first step and for making the bill.
pub fn open_hours(r: &Reader, user: &User, choice: &FromWork) -> Result<Vec<hours::BillEntry>> {
    if !user.scope(r)?.allows_client(choice.client_id) {
        return Err(Error::field("client_id", "Invalid client"));
    }
    if let (Some(a), Some(b)) = (choice.from, choice.to)
        && a > b
    {
        return Err(Error::field("from", "The period starts after it ends"));
    }
    hours::unbilled(
        r,
        &Reach {
            project_ids: projects_of(r, user, choice)?,
            client_entries: ((choice.project_ids.is_empty() || choice.no_project)
                && hours::may_bill_client_time(r, user)?)
            .then_some(choice.client_id),
            from: choice.from,
            to: choice.to,
        },
    )
}

/// What the first step offers.
#[derive(Debug, Clone, Serialize, TS)]
pub struct WorkOptions {
    pub entries: Vec<hours::BillEntry>,
    pub costs: Vec<twb_prices::projectcosts::ProjectCost>,
    pub fees: Vec<twb_prices::fees::Fee>,
    pub expenses: Vec<twb_expenses::store::Expense>,
    pub goods: Vec<twb_prices::goods::Good>,
    /// What to tell the person before the bill is made.
    pub warnings: Vec<crate::step_one::Warning>,
}

pub fn options(r: &Reader, user: &User, choice: &FromWork) -> Result<WorkOptions> {
    let entries = open_hours(r, user, choice)?;
    let projects = projects_of(r, user, choice)?;
    let mut costs = Vec::new();
    let mut goods = Vec::new();
    for project in &projects {
        costs.extend(twb_prices::projectcosts::unbilled(r, *project)?);
        goods.extend(
            twb_prices::goods::list(r, Some(*project), None, true)?
                .into_iter()
                .filter(|g| g.invoice_id.is_none()),
        );
    }
    let expenses = twb_expenses::invoice::expenses_query(
        r,
        &twb_expenses::invoice::ExpenseQuery {
            project_ids: projects.clone(),
            start: choice.from,
            end: choice.to,
            client_id: Some(choice.client_id),
            client_entries: choice.project_ids.is_empty() || choice.no_project,
            invoice_id: None,
            keep_own: false,
        },
    )?
    .into_iter()
    .filter(|e| e.billable && e.invoice_id.is_none())
    .collect();
    // Fees up to the end of the period.
    let fees = twb_prices::fees::unbilled(r, &projects, None)?
        .into_iter()
        .filter(|f| choice.to.is_none_or(|to| f.fee_date <= to))
        .collect();
    let warns = crate::step_one::warnings(
        r,
        choice.client_id,
        &projects,
        choice.from,
        choice.to,
        choice.project_ids.is_empty() || choice.no_project,
        choice.no_project,
        None,
    )?;
    Ok(WorkOptions {
        entries,
        costs,
        fees,
        expenses,
        goods,
        warnings: warns,
    })
}

fn chosen(asked: &Option<Vec<i64>>, offered: impl Iterator<Item = i64>) -> Vec<i64> {
    asked.clone().unwrap_or_else(|| offered.collect())
}

/// Makes a draft from unbilled work.
pub fn from_work(tx: &Tx, user: &User, choice: &FromWork) -> Result<Made> {
    let offered = options(tx, user, choice)?;
    let projects = projects_of(tx, user, choice)?;
    let entry_ids = chosen(&choice.time_entry_ids, offered.entries.iter().map(|e| e.id));
    let has_hours: std::collections::BTreeSet<i64> = offered
        .entries
        .iter()
        .filter_map(|e| e.project_id)
        .collect();
    let primary = choice
        .primary_project_id
        .filter(|p| projects.contains(p))
        .or_else(|| choice.project_ids.first().copied())
        .or_else(|| projects.iter().copied().find(|p| has_hours.contains(p)))
        .or_else(|| projects.first().copied())
        .filter(|_| !choice.no_project);
    // The bill's money: asked for, else that of the named project.
    let currency_code = match &choice.currency_code {
        Some(c) => Some(create::currency(c)?),
        None => Some(twb_prices::currency_for(
            tx,
            primary,
            Some(choice.client_id),
        )?),
    };
    let inv = create_bill(
        tx,
        user,
        NewBill {
            client_id: choice.client_id,
            project_id: primary,
            issue_date: choice.issue_date,
            due_date: choice.due_date,
            currency_code,
            billing_entity_id: choice.billing_entity_id,
            payment_account_id: choice.payment_account_id,
            client_entity_id: choice.client_entity_id,
            invoice_number: choice.invoice_number.clone(),
            notes: choice.notes.clone(),
            terms: choice.terms.clone(),
            tax_rate: choice.tax_rate,
            tax2_rate: choice.tax2_rate,
            tax2_compound: choice.tax2_compound,
            buyer_reference: choice.buyer_reference.clone(),
            period_start: choice.from,
            period_end: choice.to,
            ..Default::default()
        },
    )?;
    let id = inv.id;
    let added = hours::add_entries(
        tx,
        user,
        id,
        &entry_ids,
        choice.hours_layout.as_deref(),
        choice.line_template.as_deref(),
        false,
    )?;
    let mut warnings = added.warnings;
    // Work in another money stays off and is named.
    let same = |c: &str| c.eq_ignore_ascii_case(&inv.currency_code);
    let mut other = 0;
    let costs: Vec<i64> = chosen(&choice.cost_ids, offered.costs.iter().map(|c| c.id))
        .into_iter()
        .filter(|id| {
            let ok = offered
                .costs
                .iter()
                .find(|c| c.id == *id)
                .is_none_or(|c| same(&c.currency_code));
            other += usize::from(!ok);
            ok
        })
        .collect();
    if !costs.is_empty() {
        draft::add_costs(tx, user, id, &costs, choice.costs_layout.as_deref())?;
    }
    let fees = chosen(&choice.fee_ids, offered.fees.iter().map(|f| f.id));
    if !fees.is_empty() {
        draft::add_fees(tx, user, id, &fees)?;
    }
    let expenses: Vec<i64> = chosen(&choice.expense_ids, offered.expenses.iter().map(|e| e.id))
        .into_iter()
        .filter(|id| {
            let ok = offered
                .expenses
                .iter()
                .find(|e| e.id == *id)
                .is_none_or(|e| same(&e.currency_code));
            other += usize::from(!ok);
            ok
        })
        .collect();
    if !expenses.is_empty() {
        draft::add_expenses(tx, user, id, &expenses)?;
    }
    let goods: Vec<i64> = chosen(&choice.good_ids, offered.goods.iter().map(|g| g.id))
        .into_iter()
        .filter(|id| {
            let ok = offered
                .goods
                .iter()
                .find(|g| g.id == *id)
                .is_none_or(|g| same(&g.currency_code));
            other += usize::from(!ok);
            ok
        })
        .collect();
    if !goods.is_empty() {
        draft::add_goods(tx, user, id, &goods)?;
    }
    if other > 0 {
        warnings.push(format!(
            "{other} items in another currency than {} were left off.",
            inv.currency_code
        ));
    }
    Ok(Made {
        invoice: calc::recalculate(tx, id)?,
        warnings,
    })
}

/// The client page's one click: a draft with all unbilled hours of the client, hours only, no tax,
/// in the company's currency.
pub fn client_unbilled(tx: &Tx, user: &User, client_id: i64) -> Result<Made> {
    let mut choice = FromWork {
        client_id,
        time_entry_ids: Some(Vec::new()),
        cost_ids: Some(Vec::new()),
        fee_ids: Some(Vec::new()),
        expense_ids: Some(Vec::new()),
        good_ids: Some(Vec::new()),
        tax_rate: Some(Dec4::ZERO),
        currency_code: Some(twb_prices::currency_for(tx, None, None)?),
        ..Default::default()
    };
    let entries = open_hours(tx, user, &choice)?;
    if entries.is_empty() {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_REQUEST,
            "no_unbilled_entries",
            "No unbilled time entries for this client.",
        ));
    }
    // The hours of each project, the direct ones of the client last.
    let mut groups: std::collections::BTreeMap<(bool, Option<i64>), (i64, Vec<i64>)> =
        Default::default();
    for e in &entries {
        let group = groups
            .entry((e.project_id.is_none(), e.project_id))
            .or_default();
        group.0 += e.duration_seconds;
        group.1.push(e.id);
    }
    // The bill names the project with the most hours; of two equal ones, the older.
    choice.primary_project_id = groups
        .iter()
        .filter_map(|((_, project), (seconds, _))| project.map(|p| (*seconds, -p)))
        .max()
        .map(|(_, p)| -p);
    choice.no_project = choice.primary_project_id.is_none();
    // Each project's hours as on its last bill, else one line per project. All are read before
    // the new bill exists, so that it cannot count as anybody's last one.
    let mut plans = Vec::new();
    for ((_, project), (_, ids)) in groups {
        let asked = (!hours::has_last_layout(tx, project)?).then_some("project");
        let (layout, template) = hours::layout_for(tx, project, asked, None)?;
        plans.push((layout, template, ids));
    }
    let mut made = from_work(tx, user, &choice)?;
    let id = made.invoice.id;
    for (layout, template, ids) in plans {
        let added = hours::add_entries(
            tx,
            user,
            id,
            &ids,
            Some(layout.name()),
            Some(&template),
            false,
        )?;
        made.warnings.extend(added.warnings);
    }
    made.invoice = calc::recalculate(tx, id)?;
    Ok(made)
}

/// A new draft with the same header, lines and typed-in goods. Hours, costs and expenses stay on the
/// original: nothing is billed twice.
pub fn duplicate(tx: &Tx, user: &User, id: i64) -> Result<Invoice> {
    let old = store::get(tx, id)?;
    let d = old.decimals();
    let today = tx.today()?;
    let copy = create_bill(
        tx,
        user,
        NewBill {
            client_id: old.client_id,
            project_id: old.project_id,
            issue_date: Some(today),
            due_date: Some(old.due_date.add_days(30).max(today)),
            currency_code: Some(old.currency_code.clone()),
            client_name: Some(old.client_name.clone()),
            client_email: old.client_email.clone(),
            client_address: old.client_address.clone(),
            buyer_reference: old.buyer_reference.clone(),
            notes: old.notes.clone(),
            terms: old.terms.clone(),
            tax_rate: Some(old.tax_rate),
            tax2_rate: old.tax2_rate,
            tax2_compound: old.tax2_compound,
            discount_percent: Some(old.discount_percent),
            discount_amount: Some(old.discount_amount),
            vat_category: old.vat_category.clone(),
            vat_exemption_reason: old.vat_exemption_reason.clone(),
            vat_exemption_code: old.vat_exemption_code.clone(),
            billing_entity_id: old.billing_entity_id,
            payment_account_id: old.payment_account_id,
            client_entity_id: old.client_entity_id,
            template_id: old.template_id,
            ..Default::default()
        },
    )?;
    for item in store::items(tx, id)? {
        let mut new = store::blank_item(copy.id, item.position);
        new.description = item.description;
        new.quantity = item.quantity;
        new.unit_price = item.unit_price;
        new.tax_rate = item.tax_rate;
        new.tax2_applies = item.tax2_applies;
        new.vat_category = item.vat_category;
        new.discount_percent = item.discount_percent;
        new.discount_amount = item.discount_amount;
        new.kind = if matches!(item.kind.as_str(), "time" | "manual_hours") {
            "manual_hours".into()
        } else {
            "manual".into()
        };
        store::insert_item(tx, &new, d)?;
    }
    for good in twb_prices::goods::list(tx, None, Some(id), false)? {
        twb_prices::goods::create(
            tx,
            &twb_prices::goods::GoodInput {
                name: Some(good.name),
                description: good.description,
                category: Some(good.category),
                quantity: Some(good.quantity),
                unit_price: Some(good.unit_price),
                sku: good.sku,
                billable: Some(good.billable),
                currency_code: Some(copy.currency_code.clone()),
                stock_item_id: None,
            },
            &twb_prices::goods::Place {
                project_id: None,
                invoice_id: Some(copy.id),
                currency_code: copy.currency_code.clone(),
                created_by: user.id,
                stock_item_id: good.stock_item_id,
            },
        )?;
    }
    calc::recalculate(tx, copy.id)
}

const REASON_MAX: usize = 500;

fn correctable(tx: &Tx, id: i64, reason: &str) -> Result<(Invoice, String)> {
    let inv = store::get(tx, id)?;
    if !matches!(
        inv.status(),
        Status::Issued | Status::Sent | Status::Overdue
    ) {
        return Err(Error::conflict(
            "Only an issued, unpaid invoice can be corrected.",
        ));
    }
    if status::has_payments(tx, &inv)? {
        return Err(Error::conflict(
            "Money was received on this invoice. Correct it with a credit note instead.",
        )
        .with("reason", "has_payments"));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field(
            "reason",
            "Enter the reason for the cancellation.",
        ));
    }
    Ok((inv, reason.chars().take(REASON_MAX).collect()))
}

fn cancel_with(tx: &Tx, id: i64, reason: &str) -> Result<Invoice> {
    let out = status::set(
        tx,
        id,
        &StatusChange {
            new_status: "cancelled".into(),
            ..Default::default()
        },
    )?;
    tx.execute(
        "UPDATE invoices SET cancel_reason = ?1 WHERE id = ?2",
        params![reason, id],
    )?;
    tx.log(
        Change::updated("invoice", id, &out.invoice_number)
            .describe(format!("Cancelled: {reason}")),
    )?;
    store::get(tx, id)
}

/// Cancels an issued bill; its hours, costs, expenses and prepaid hours are free again.
pub fn cancel(tx: &Tx, id: i64, reason: &str) -> Result<Invoice> {
    let (_, reason) = correctable(tx, id, reason)?;
    cancel_with(tx, id, &reason)
}

/// The number of the first bill of a chain of reissues: a reissue of ACME-20-2 is ACME-20-3.
fn root_number(r: &Reader, inv: &Invoice) -> Result<String> {
    let mut current = inv.clone();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(previous) = current.reissue_of_id
        && seen.insert(current.id)
    {
        match store::find(r, previous)? {
            Some(found) => current = found,
            None => break,
        }
    }
    Ok(current.invoice_number)
}

/// Cancels an issued bill and copies it into a new draft that bills the same work.
pub fn reissue(tx: &Tx, user: &User, id: i64, reason: &str) -> Result<Invoice> {
    let (old, reason) = correctable(tx, id, reason)?;
    // Read what is billed before the cancellation lets it go.
    let items = store::items(tx, id)?;
    let mut links: Vec<(Option<i64>, i64, Dec4)> = Vec::new();
    {
        let mut q = tx.prepare(
            "SELECT invoice_item_id, time_entry_id, hours FROM invoice_time_links
             WHERE invoice_id = ?1 AND released_at IS NULL ORDER BY id",
        )?;
        for row in q.query_map([id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))? {
            links.push(row?);
        }
    }
    let ids = |sql: &str| -> Result<Vec<(i64, Option<i64>)>> {
        let mut q = tx.prepare(sql)?;
        let rows = q.query_map([id], |x| Ok((x.get(0)?, x.get(1)?)))?;
        Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
    };
    let expenses = ids("SELECT id, NULL FROM expenses WHERE invoice_id = ?1")?;

    let mut copy = create_bill(
        tx,
        user,
        NewBill {
            client_id: old.client_id,
            project_id: old.project_id,
            issue_date: Some(old.issue_date),
            due_date: Some(old.due_date),
            currency_code: Some(old.currency_code.clone()),
            client_name: Some(old.client_name.clone()),
            client_email: old.client_email.clone(),
            client_address: old.client_address.clone(),
            buyer_reference: old.buyer_reference.clone(),
            notes: old.notes.clone(),
            terms: old.terms.clone(),
            tax_rate: Some(old.tax_rate),
            tax2_rate: old.tax2_rate,
            tax2_compound: old.tax2_compound,
            discount_percent: Some(old.discount_percent),
            discount_amount: Some(old.discount_amount),
            vat_category: old.vat_category.clone(),
            vat_exemption_reason: old.vat_exemption_reason.clone(),
            vat_exemption_code: old.vat_exemption_code.clone(),
            cig: old.cig.clone(),
            cup: old.cup.clone(),
            billing_entity_id: old.billing_entity_id,
            payment_account_id: old.payment_account_id,
            client_entity_id: old.client_entity_id,
            quote_id: old.quote_id,
            template_id: old.template_id,
            period_start: old.period_start,
            period_end: old.period_end,
            ..Default::default()
        },
    )?;
    // With number series the reissue of ACME-20 is ACME-20-2: the series does not move, and the
    // client gets the same printed number again.
    if old.billing_entity_id.is_some()
        && numbering::numbers_by_series(tx, old.billing_entity_id)?
        && !numbering::is_draft_placeholder(&old.invoice_number)
    {
        let number = numbering::unique_number(tx, &root_number(tx, &old)?, Some(copy.id))?;
        let printed = old.display_number().to_owned();
        tx.execute(
            "UPDATE invoices SET invoice_number = ?1, printed_number = ?2, printed_number_edited = 0,
               number_series_id = ?3 WHERE id = ?4",
            params![number, printed, old.number_series_id, copy.id],
        )?;
    }
    tx.execute(
        "UPDATE invoices SET reissue_of_id = ?1, hours_layout = ?2, line_template = ?3,
           costs_layout = ?4, pdf_template_ref = ?5, reminder_policy_id = ?6, attach_receipts = ?7,
           attach_bills = ?8 WHERE id = ?9",
        params![
            id,
            old.hours_layout,
            old.line_template,
            old.costs_layout,
            old.pdf_template_ref,
            old.reminder_policy_id,
            old.attach_receipts,
            old.attach_bills,
            copy.id
        ],
    )?;
    let mut lines = std::collections::BTreeMap::new();
    for item in &items {
        let mut new = item.clone();
        new.invoice_id = copy.id;
        lines.insert(item.id, store::insert_item(tx, &new, copy.decimals())?);
    }
    let moved = |line: Option<i64>| line.and_then(|l| lines.get(&l).copied());
    // What stays billed moves to the draft first, so cancelling does not give it back.
    twb_prices::goods::hand_back(tx, id, Some(copy.id))?;
    twb_prices::fees::move_to(tx, copy.id, &lines)?;
    let moved_lines: std::collections::BTreeMap<i64, i64> =
        lines.iter().map(|(old, new)| (*old, *new)).collect();
    twb_prices::costlines::move_to(tx, id, copy.id, &moved_lines)?;
    for (expense, _) in expenses {
        twb_expenses::invoice::mark_as_invoiced(tx, expense, copy.id)?;
    }
    twb_prices::prepaid::move_invoice(tx, id, copy.id)?;
    cancel_with(tx, id, &reason)?;
    // The same hours on the copied lines.
    for (line, entry, hours_billed) in links {
        let line = moved(line);
        hours::link(tx, copy.id, line, entry, hours_billed, user.id)?;
    }
    copy = calc::recalculate(tx, copy.id)?;
    tx.log(
        Change::updated("invoice", id, &old.invoice_number)
            .describe(format!("Reissued as {}: {reason}", copy.invoice_number)),
    )?;
    Ok(copy)
}

/// What a change of many bills did.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct Bulk {
    pub done: usize,
    /// One sentence per bill that was left alone.
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

const BULK_MAX: usize = 500;

fn each(
    tx: &Tx,
    user: &User,
    ids: &[i64],
    mut act: impl FnMut(&Invoice, &mut Bulk) -> Result<bool>,
) -> Result<Bulk> {
    if ids.is_empty() || ids.len() > BULK_MAX {
        return Err(Error::field("invoice_ids", "Choose 1 to 500 invoices."));
    }
    let mut out = Bulk::default();
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        let Some(inv) = store::find(tx, id)? else {
            continue;
        };
        // Another person's bill is not named.
        if !store::may_see(user, &inv) {
            continue;
        }
        // One bill that cannot take the change leaves the others alone.
        tx.execute_batch("SAVEPOINT bulk_one")?;
        match act(&inv, &mut out) {
            Ok(done) => {
                tx.execute_batch("RELEASE bulk_one")?;
                out.done += usize::from(done);
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO bulk_one; RELEASE bulk_one")?;
                out.skipped
                    .push(format!("{}: {}", inv.invoice_number, e.message));
            }
        }
    }
    Ok(out)
}

pub fn bulk_delete(tx: &Tx, user: &User, ids: &[i64]) -> Result<Bulk> {
    each(tx, user, ids, |inv, out| {
        if let Some(gap) = status::delete(tx, inv.id)? {
            out.warnings.push(gap);
        }
        Ok(true)
    })
}

pub fn bulk_status(tx: &Tx, user: &User, ids: &[i64], new_status: &str) -> Result<Bulk> {
    let change = StatusChange {
        new_status: new_status.into(),
        ..Default::default()
    };
    if Status::parse(new_status).is_none() || new_status == "written_off" {
        return Err(Error::field("status", "Unknown status."));
    }
    each(tx, user, ids, |inv, _| {
        status::set(tx, inv.id, &change)?;
        Ok(true)
    })
}

/// Which numbers the chosen drafts would get from their series. Writes nothing.
pub fn assign_preview(
    r: &Reader,
    user: &User,
    ids: &[i64],
) -> Result<Vec<twb_core::serde_json::Value>> {
    let mut drafts = Vec::new();
    for id in ids.iter().take(BULK_MAX) {
        if let Some(inv) = store::find(r, *id)?
            && store::may_see(user, &inv)
            && inv.is_draft()
        {
            drafts.push(create::number_of(&inv));
        }
    }
    let preview = numbering::assign_from_series_preview(r, &drafts)?;
    Ok(vec![twb_core::serde_json::to_value(preview)?])
}

/// The chosen drafts give up their number and get one from their series when issued.
pub fn assign_series(tx: &Tx, user: &User, ids: &[i64]) -> Result<Bulk> {
    each(tx, user, ids, |inv, out| {
        if !inv.is_draft()
            || numbering::is_draft_placeholder(&inv.invoice_number)
            || !numbering::numbers_by_series(tx, inv.billing_entity_id)?
        {
            return Ok(false);
        }
        if let Some(gap) = numbering::gap_warning(tx, &create::number_of(inv))? {
            out.warnings.push(format!(
                "{gap} will become a gap: later invoices of the series skipped it."
            ));
        }
        tx.execute(
            "UPDATE invoices SET invoice_number = ?1, printed_number = NULL, printed_number_edited = 0,
               number_series_id = NULL WHERE id = ?2",
            params![numbering::name_new_draft(inv.id, "DRAFT-new"), inv.id],
        )?;
        Ok(true)
    })
}

/// Makes a draft for one project from chosen time entries (old `from-time-entries`).
#[allow(clippy::too_many_arguments)]
pub fn from_entries(
    tx: &Tx,
    user: &User,
    project_id: i64,
    entry_ids: &[i64],
    issue_date: Option<Date>,
    due_date: Option<Date>,
    layout: Option<&str>,
    template: Option<&str>,
) -> Result<Made> {
    let client: i64 = tx
        .query_row(
            "SELECT client_id FROM projects WHERE id = ?1 AND client_id IS NOT NULL",
            [project_id],
            |x| x.get(0),
        )
        .map_err(|_| Error::field("project_id", "Invalid project"))?;
    if entry_ids.is_empty() {
        return Err(Error::field("time_entry_ids", "time_entry_ids is required"));
    }
    from_work(
        tx,
        user,
        &FromWork {
            client_id: client,
            project_ids: vec![project_id],
            issue_date,
            due_date,
            time_entry_ids: Some(entry_ids.to_vec()),
            cost_ids: Some(Vec::new()),
            fee_ids: Some(Vec::new()),
            expense_ids: Some(Vec::new()),
            good_ids: Some(Vec::new()),
            hours_layout: layout.map(str::to_owned),
            line_template: template.map(str::to_owned),
            ..Default::default()
        },
    )
}
