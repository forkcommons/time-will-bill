//! Reading and writing `credit_notes` and `credit_note_items`, and what a credit note does to its
//! bill (a full credit cancels it through the bills area).

use std::collections::HashMap;

use serde::Serialize;
use ts_rs::TS;
use twb_bills::math::{self, Billed, CreditLine, Discount, Line};
use twb_bills::store::{Invoice, audience as invoice_audience, items as bill_items, may_see};
use twb_bills::{calc, status as bill_status, store as bills_store};
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::json;
use twb_core::{
    Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx,
    User, list,
};

use crate::rules::{self, BillTotals, TaxLineView};

#[derive(Debug, Clone, Serialize, TS)]
pub struct CreditNote {
    pub id: i64,
    pub invoice_id: i64,
    pub credit_number: String,
    pub amount: Dec4,
    pub reason: Option<String>,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub status: String,
    pub issue_date: Option<Date>,
    pub currency_code: String,
    pub subtotal: Dec4,
    pub tax_amount: Dec4,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
    pub tax_rate: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub vat_category: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CreditNoteItem {
    pub id: i64,
    pub credit_note_id: i64,
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub tax_rate: Option<Dec4>,
    pub tax2_applies: bool,
    pub vat_category: Option<String>,
    pub discount_percent: Dec4,
    pub discount_amount: Dec4,
    pub position: i64,
    pub invoice_item_id: Option<i64>,
    pub created_at: Instant,
}

/// A credit note with its lines and printed tax rows.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CreditNoteView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub note: CreditNote,
    pub invoice_number: String,
    pub client_name: String,
    pub items: Vec<CreditNoteItem>,
    pub tax_lines: Vec<TaxLineView>,
}

const NOTE_COLUMNS: &str = "id, invoice_id, credit_number, amount, reason, created_by, created_at,
  updated_at, status, issue_date, currency_code, subtotal, tax_amount, tax2_amount, total_amount,
  tax_rate, tax2_rate, tax2_compound, vat_category, notes";

fn read_note(row: &Row) -> twb_core::rusqlite::Result<CreditNote> {
    let amount = |v: Option<Dec4>| v.unwrap_or(Dec4::ZERO);
    let rate = |v: Option<Dec4>| v.unwrap_or(Dec4::ZERO);
    Ok(CreditNote {
        id: row.get(0)?,
        invoice_id: row.get(1)?,
        credit_number: row.get(2)?,
        amount: amount(row.get(3)?),
        reason: row.get(4)?,
        created_by: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        status: row.get(8)?,
        issue_date: row.get(9)?,
        currency_code: row
            .get::<_, Option<String>>(10)?
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "EUR".into()),
        subtotal: amount(row.get(11)?),
        tax_amount: amount(row.get(12)?),
        tax2_amount: amount(row.get(13)?),
        total_amount: amount(row.get(14)?),
        tax_rate: rate(row.get(15)?),
        tax2_rate: row.get(16)?,
        tax2_compound: row.get(17)?,
        vat_category: row.get(18)?,
        notes: row.get(19)?,
    })
}

const ITEM_COLUMNS: &str = "id, credit_note_id, description, quantity, unit_price, total_amount,
  tax_rate, tax2_applies, vat_category, discount_percent, discount_amount, position,
  invoice_item_id, created_at";

fn read_item(row: &Row) -> twb_core::rusqlite::Result<CreditNoteItem> {
    Ok(CreditNoteItem {
        id: row.get(0)?,
        credit_note_id: row.get(1)?,
        description: row.get(2)?,
        quantity: row.get(3)?,
        unit_price: row.get(4)?,
        total_amount: row.get(5)?,
        tax_rate: row.get(6)?,
        tax2_applies: row.get(7)?,
        vat_category: row.get(8)?,
        discount_percent: row.get::<_, Option<Dec4>>(9)?.unwrap_or(Dec4::ZERO),
        discount_amount: row.get::<_, Option<Dec4>>(10)?.unwrap_or(Dec4::ZERO),
        position: row.get::<_, Option<i64>>(11)?.unwrap_or(0),
        invoice_item_id: row.get(12)?,
        created_at: row.get(13)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<CreditNote>> {
    Ok(r.query_row(
        &format!("SELECT {NOTE_COLUMNS} FROM credit_notes WHERE id = ?1"),
        [id],
        read_note,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<CreditNote> {
    find(r, id)?.ok_or_else(|| Error::not_found("Credit note not found"))
}

pub fn items(r: &Reader, credit_note: i64) -> Result<Vec<CreditNoteItem>> {
    let mut q = r.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM credit_note_items WHERE credit_note_id = ?1 ORDER BY position, id"
    ))?;
    let rows = q.query_map([credit_note], read_item)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn missing() -> Error {
    Error::not_found("Credit note not found")
}

/// The credit note and its bill, for a person who may see the bill.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<(CreditNote, Invoice)> {
    let note = find(r, id)?.ok_or_else(missing)?;
    let invoice = bills_store::find(r, note.invoice_id)?.ok_or_else(missing)?;
    if !may_see(user, &invoice) {
        return Err(missing());
    }
    Ok((note, invoice))
}

pub fn view_of(r: &Reader, note: &CreditNote, invoice: &Invoice) -> Result<CreditNoteView> {
    let items = items(r, note.id)?;
    let tax_lines = rules::tax_lines(note, &items, invoice.decimals())?;
    Ok(CreditNoteView {
        note: note.clone(),
        invoice_number: invoice.display_number().to_owned(),
        client_name: invoice.client_name.clone(),
        items,
        tax_lines,
    })
}

pub fn view(r: &Reader, id: i64) -> Result<CreditNoteView> {
    let note = get(r, id)?;
    let invoice = bills_store::get(r, note.invoice_id)?;
    view_of(r, &note, &invoice)
}

/// One page of the credit notes of the bills this person may see.
pub fn page(
    r: &Reader,
    user: &User,
    query: &ListQuery,
    invoice_id: Option<i64>,
) -> Result<Page<CreditNoteView>> {
    const SPEC: ListSpec = ListSpec {
        select:
            "c.id, c.invoice_id, c.credit_number, c.amount, c.reason, c.created_by, c.created_at,
            c.updated_at, c.status, c.issue_date, c.currency_code, c.subtotal, c.tax_amount,
            c.tax2_amount, c.total_amount, c.tax_rate, c.tax2_rate, c.tax2_compound, c.vat_category,
            c.notes",
        from: "credit_notes c JOIN invoices i ON i.id = c.invoice_id",
        sort: &[
            ("number", "c.credit_number"),
            ("credit_number", "c.credit_number"),
            ("created", "c.created_at"),
            ("status", "c.status"),
            ("invoice", "i.invoice_number"),
            ("issue_date", "c.issue_date"),
        ],
        price_sort: &[
            ("total", "c.total_amount"),
            ("total_amount", "c.total_amount"),
        ],
        cost_sort: &[],
        default_sort: "-created",
        search: &[
            "c.credit_number",
            "c.reason",
            "i.invoice_number",
            "i.client_name",
        ],
    };
    if let Some(id) = invoice_id {
        bills_store::find(r, id)?
            .filter(|inv| may_see(user, inv))
            .ok_or_else(|| Error::not_found("Invoice not found"))?;
    }
    let mut filter = Filter::new();
    if !user.is_admin {
        filter.bind("i.created_by = ?", user.id);
    }
    if let Some(id) = invoice_id {
        filter.bind("c.invoice_id = ?", id);
    }
    let found = list(r, user, &SPEC, query, filter, read_note)?;
    let mut views = Vec::with_capacity(found.items.len());
    for note in &found.items {
        views.push(view(r, note.id)?);
    }
    Ok(Page {
        items: views,
        total: found.total,
        page: found.page,
        per_page: found.per_page,
    })
}

/// What a new credit note asks.
#[derive(Debug, Clone, Default)]
pub struct NewCreditNote {
    pub invoice_id: i64,
    /// `amount` (default), `full` or `partial`.
    pub kind: Option<String>,
    pub amount: Option<Dec4>,
    pub reason: Option<String>,
    pub description: Option<String>,
    pub items: Option<Vec<NewCreditItem>>,
    /// Empty: true for a full credit, false otherwise.
    pub auto_issue: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct NewCreditItem {
    pub invoice_item_id: Option<i64>,
    pub quantity: Option<Dec4>,
}

struct BilledLine {
    math: Billed,
    description: String,
    item_tax_rate: Option<Dec4>,
}

/// Everything the bill charges, in print order: its lines, then goods, then expenses
/// (`CreditNoteService._billed_lines`).
fn billed_lines(r: &Reader, inv: &Invoice) -> Result<Vec<BilledLine>> {
    let d = inv.decimals();
    let mut out = Vec::new();
    for item in bill_items(r, inv.id)? {
        let net = math::line_amount(&item.math(), d)?;
        out.push(BilledLine {
            description: item.description.clone(),
            item_tax_rate: item.tax_rate,
            math: Billed {
                item_id: Some(item.id),
                quantity: item.quantity,
                unit_price: item.unit_price,
                line: Line {
                    net,
                    rate: item.tax_rate,
                    tax2_applies: item.tax2_applies,
                    category: item.vat_category.clone(),
                },
            },
        });
    }
    {
        let mut q = r.prepare(
            "SELECT name, quantity, unit_price, total_amount FROM extra_goods
             WHERE invoice_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([inv.id], |x| {
            Ok((
                x.get::<_, String>(0)?,
                x.get::<_, Dec4>(1)?,
                x.get::<_, Dec4>(2)?,
                x.get::<_, Dec4>(3)?,
            ))
        })?;
        for row in rows {
            let (name, quantity, unit_price, total) = row?;
            let net = total.round_to(d)?;
            out.push(BilledLine {
                description: name,
                item_tax_rate: None,
                math: Billed {
                    item_id: None,
                    quantity,
                    unit_price,
                    line: Line::new(net),
                },
            });
        }
    }
    {
        let mut q = r.prepare(
            "SELECT title, amount + coalesce(tax_amount, 0) FROM expenses
             WHERE invoice_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([inv.id], |x| {
            Ok((x.get::<_, String>(0)?, x.get::<_, Dec4>(1)?))
        })?;
        for row in rows {
            let (title, total) = row?;
            let net = total.round_to(d)?;
            out.push(BilledLine {
                description: title,
                item_tax_rate: None,
                math: Billed {
                    item_id: None,
                    quantity: Dec4::from_int(1)?,
                    unit_price: net,
                    line: Line::new(net),
                },
            });
        }
    }
    Ok(out)
}

/// The total of every credit note of a bill (draft ones too).
fn credited_amount(r: &Reader, invoice_id: i64) -> Result<Dec4> {
    let value: Dec4 = r.query_row(
        "SELECT coalesce(sum(total_amount), 0) FROM credit_notes WHERE invoice_id = ?1",
        [invoice_id],
        |x| x.get(0),
    )?;
    Ok(value)
}

/// How much of one bill line is already credited on this bill (draft credit notes too).
fn credited_quantity(r: &Reader, invoice_id: i64, invoice_item_id: i64) -> Result<Dec4> {
    let value: Dec4 = r.query_row(
        "SELECT coalesce(sum(ci.quantity), 0) FROM credit_note_items ci
         JOIN credit_notes c ON c.id = ci.credit_note_id
         WHERE c.invoice_id = ?1 AND ci.invoice_item_id = ?2",
        params![invoice_id, invoice_item_id],
        |x| x.get(0),
    )?;
    Ok(value)
}

fn over_quantity() -> Error {
    Error::conflict("This credit note asks for more than the open quantity of a bill line.")
        .with("reason", "over_quantity")
}

fn over_amount() -> Error {
    Error::conflict("This credit note is more than the open amount of the bill.")
        .with("reason", "over_amount")
}

fn money_field(name: &'static str, value: &serde_json::Value) -> Result<Dec4> {
    serde_json::from_value::<Dec4>(value.clone()).map_err(|_| Error::field(name, "Invalid amount"))
}

pub fn create(tx: &Tx, user: &User, new: NewCreditNote) -> Result<CreditNoteView> {
    let inv = bills_store::visible(tx, user, new.invoice_id)
        .map_err(|_| Error::not_found("Invoice not found"))?;
    let d = inv.decimals();
    let now = tx.now();
    let kind = new
        .kind
        .as_deref()
        .map(|k| k.trim().to_lowercase())
        .filter(|k| !k.is_empty())
        .unwrap_or_else(|| "amount".into());
    if !rules::KINDS.contains(&kind.as_str()) {
        return Err(Error::field("kind", "Choose full, partial or amount."));
    }
    let reason = new.reason.clone().unwrap_or_default();
    let mut note = CreditNote {
        id: 0,
        invoice_id: inv.id,
        credit_number: rules::next_number(tx)?,
        amount: Dec4::ZERO,
        reason: Some(reason.clone()),
        created_by: user.id,
        created_at: now,
        updated_at: now,
        status: "draft".into(),
        issue_date: None,
        currency_code: inv.currency_code.clone(),
        subtotal: Dec4::ZERO,
        tax_amount: Dec4::ZERO,
        tax2_amount: Dec4::ZERO,
        total_amount: Dec4::ZERO,
        tax_rate: inv.tax_rate,
        tax2_rate: inv.tax2_rate,
        tax2_compound: inv.tax2_compound,
        vat_category: inv.vat_category.clone(),
        notes: Some(reason.clone()),
    };
    let mut built: Vec<CreditNoteItem> = Vec::new();
    let mut bill_totals: Option<BillTotals> = None;
    match kind.as_str() {
        "amount" => {
            let amount = new
                .amount
                .ok_or_else(|| Error::field("amount", "amount is required"))?;
            if amount <= Dec4::ZERO {
                return Err(Error::field("amount", "Amount must be greater than zero"));
            }
            let open = calc::open_amount(tx, &inv)?;
            if open <= Dec4::ZERO || amount > open {
                return Err(over_amount());
            }
            note.tax_rate = Dec4::ZERO;
            note.tax2_rate = None;
            note.tax2_compound = false;
            note.tax2_amount = Dec4::ZERO;
            let description = new
                .description
                .clone()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| {
                    if reason.trim().is_empty() {
                        "Credit".into()
                    } else {
                        reason.clone()
                    }
                });
            built.push(CreditNoteItem {
                id: 0,
                credit_note_id: 0,
                description,
                quantity: Dec4::from_int(1)?,
                unit_price: amount,
                total_amount: amount.round_to(d)?,
                tax_rate: Some(Dec4::ZERO),
                tax2_applies: true,
                vat_category: note.vat_category.clone(),
                discount_percent: Dec4::ZERO,
                discount_amount: Dec4::ZERO,
                position: 0,
                invoice_item_id: None,
                created_at: now,
            });
        }
        "full" | "partial" => {
            let lines = billed_lines(tx, &inv)?;
            let wanted: Option<HashMap<i64, Option<Dec4>>> = if kind == "full" {
                for line in &lines {
                    if let Some(id) = line.math.item_id
                        && !line.math.quantity.is_zero()
                    {
                        let credited = credited_quantity(tx, inv.id, id)?;
                        let open = line.math.quantity.sub(credited)?;
                        if open < line.math.quantity {
                            return Err(over_quantity());
                        }
                    }
                }
                None
            } else {
                let specs = new.items.clone().unwrap_or_default();
                if specs.is_empty() {
                    return Err(Error::field("items", "Choose at least one bill line."));
                }
                let mut map: HashMap<i64, Option<Dec4>> = HashMap::new();
                for spec in specs {
                    let id = spec
                        .invoice_item_id
                        .ok_or_else(|| Error::field("invoice_item_id", "Choose a bill line."))?;
                    let line = lines
                        .iter()
                        .find(|l| l.math.item_id == Some(id))
                        .ok_or_else(|| Error::field("invoice_item_id", "Unknown bill line."))?;
                    if map.contains_key(&id) {
                        return Err(Error::field("items", "A bill line is named twice."));
                    }
                    let credited = credited_quantity(tx, inv.id, id)?;
                    let open = line.math.quantity.sub(credited)?;
                    if open <= Dec4::ZERO {
                        return Err(over_quantity());
                    }
                    let asked = match spec.quantity {
                        Some(q) if !q.is_zero() => {
                            if q.is_negative() {
                                return Err(Error::field(
                                    "quantity",
                                    "The quantity must be greater than zero.",
                                ));
                            }
                            q
                        }
                        _ => open,
                    };
                    if asked > open {
                        return Err(over_quantity());
                    }
                    map.insert(id, Some(asked));
                }
                Some(map)
            };
            let math_lines: Vec<Billed> = lines.iter().map(|l| l.math.clone()).collect();
            let credit_lines: Vec<CreditLine> = math::credit_lines(
                &math_lines,
                Discount {
                    percent: inv.discount_percent,
                    amount: inv.discount_amount,
                },
                inv.subtotal,
                wanted.as_ref(),
                d,
            )?;
            let selected: Vec<&BilledLine> = lines
                .iter()
                .filter(|l| match &wanted {
                    None => true,
                    Some(map) => l.math.item_id.is_some_and(|id| map.contains_key(&id)),
                })
                .collect();
            if selected.len() != credit_lines.len() {
                return Err(Error::internal(
                    "credit lines do not match the selected bill lines",
                ));
            }
            for (pos, (line, credit)) in selected.iter().zip(credit_lines.iter()).enumerate() {
                built.push(CreditNoteItem {
                    id: 0,
                    credit_note_id: 0,
                    description: line.description.clone(),
                    quantity: credit.quantity,
                    unit_price: credit.unit_price,
                    total_amount: credit.line.net,
                    tax_rate: line.item_tax_rate,
                    tax2_applies: credit.line.tax2_applies,
                    vat_category: credit.line.category.clone(),
                    discount_percent: Dec4::ZERO,
                    discount_amount: credit.discount_amount,
                    position: i64::try_from(pos).unwrap_or(0),
                    invoice_item_id: credit.item_id,
                    created_at: now,
                });
            }
            if kind == "full" {
                bill_totals = Some(BillTotals {
                    subtotal: inv.subtotal.round_to(d)?,
                    tax_amount: inv.tax_amount.round_to(d)?,
                    tax2_amount: inv.tax2_amount.round_to(d)?,
                    total_amount: inv.total_amount.round_to(d)?,
                });
            }
        }
        _ => unreachable!(),
    }
    let totals = rules::totals_for(&note, &built, bill_totals.as_ref(), d)?;
    if kind == "partial" {
        let open = calc::open_amount(tx, &inv)?;
        if open <= Dec4::ZERO || totals.total_amount > open {
            return Err(over_amount());
        }
    }
    // All credit notes of a bill together never go over its total.
    let already = credited_amount(tx, inv.id)?;
    let room = inv.total_amount.round_to(d)?.sub(already)?;
    if totals.total_amount > room {
        return Err(over_amount());
    }
    note.subtotal = totals.subtotal;
    note.tax_amount = totals.tax_amount;
    note.tax2_amount = totals.tax2_amount;
    note.total_amount = totals.total_amount;
    note.amount = totals.total_amount;

    tx.execute(
        "INSERT INTO credit_notes (invoice_id, credit_number, amount, reason, created_by, created_at,
           updated_at, status, issue_date, currency_code, subtotal, tax_amount, tax2_amount,
           total_amount, tax_rate, tax2_rate, tax2_compound, vat_category, notes)
         VALUES (?1,?2,?3,?4,?5,?6,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
        params![
            note.invoice_id,
            note.credit_number,
            note.amount,
            note.reason,
            note.created_by,
            note.created_at,
            note.status,
            note.issue_date,
            note.currency_code,
            note.subtotal,
            note.tax_amount,
            note.tax2_amount,
            note.total_amount,
            note.tax_rate,
            note.tax2_rate,
            note.tax2_compound,
            note.vat_category,
            note.notes
        ],
    )?;
    let id = tx.last_insert_rowid();
    note.id = id;
    for item in &mut built {
        item.credit_note_id = id;
        tx.execute(
            "INSERT INTO credit_note_items (credit_note_id, description, quantity, unit_price,
               total_amount, tax_rate, tax2_applies, vat_category, discount_percent, discount_amount,
               position, invoice_item_id, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                item.credit_note_id,
                item.description,
                item.quantity,
                item.unit_price,
                item.total_amount,
                item.tax_rate,
                item.tax2_applies,
                item.vat_category,
                item.discount_percent,
                item.discount_amount,
                item.position,
                item.invoice_item_id,
                item.created_at
            ],
        )?;
        item.id = tx.last_insert_rowid();
    }
    let auto_issue = new.auto_issue.unwrap_or(kind == "full");
    if auto_issue {
        issue_one(tx, &mut note)?;
        if kind == "full" {
            let cancel_reason = if reason.trim().is_empty() {
                format!("Credit note {}", note.credit_number)
            } else {
                reason.clone()
            };
            bill_status::settle(tx, inv.id, None, Some(&cancel_reason))?;
        }
    }
    let note = get(tx, id)?;
    tx.log(Change::created("credit_note", id, &note.credit_number).after(&note))?;
    tx.event_for(
        "credit_note.created",
        json!({
            "id": id,
            "credit_note_id": id,
            "credit_number": note.credit_number,
            "invoice_id": note.invoice_id,
            "amount": note.amount,
            "status": note.status,
        }),
        &invoice_audience(&inv),
    )?;
    view_of(tx, &note, &inv)
}

fn issue_one(tx: &Tx, note: &mut CreditNote) -> Result<()> {
    if note.status != "draft" {
        return Ok(());
    }
    note.status = "issued".into();
    if note.issue_date.is_none() {
        note.issue_date = Some(tx.today()?);
    }
    note.updated_at = tx.now();
    tx.execute(
        "UPDATE credit_notes SET status = 'issued', issue_date = ?1, updated_at = ?2 WHERE id = ?3",
        params![note.issue_date, note.updated_at, note.id],
    )?;
    Ok(())
}

/// Marks a draft credit note as issued and gives it the office's day. Issued notes stay as they are.
pub fn issue(tx: &Tx, user: &User, id: i64) -> Result<CreditNoteView> {
    let (mut note, inv) = visible(tx, user, id)?;
    let before = note.clone();
    if note.status == "draft" {
        issue_one(tx, &mut note)?;
        let after = get(tx, id)?;
        tx.log(
            Change::updated("credit_note", id, &after.credit_number)
                .before(&before)
                .after(&after),
        )?;
    }
    view_of(tx, &get(tx, id)?, &inv)
}

#[derive(Debug, Clone, Default)]
pub struct Edit {
    pub reason: Option<Option<String>>,
    pub amount: Option<Dec4>,
    pub tax_rate: Option<Dec4>,
    pub tax2_rate: Option<Option<Dec4>>,
    pub tax2_compound: Option<bool>,
}

pub fn update(tx: &Tx, user: &User, id: i64, edit: Edit) -> Result<CreditNoteView> {
    let (before, inv) = visible(tx, user, id)?;
    if before.status != "draft" {
        return Err(Error::conflict(
            "An issued credit note cannot be changed.",
        ));
    }
    let d = inv.decimals();
    let mut note = before.clone();
    if let Some(reason) = edit.reason {
        note.reason = reason;
    }
    let mut amount_changed = false;
    if let Some(amount) = edit.amount {
        if amount <= Dec4::ZERO {
            return Err(Error::field("amount", "Amount must be greater than zero"));
        }
        note.amount = amount.round_to(d)?;
        amount_changed = true;
    }
    if amount_changed {
        let old_items = items(tx, id)?;
        // A free amount credit note has one line that carries its amount.
        if old_items.len() == 1 && old_items[0].invoice_item_id.is_none() {
            tx.execute(
                "UPDATE credit_note_items SET unit_price = ?1, total_amount = ?2 WHERE id = ?3",
                params![note.amount, note.amount, old_items[0].id],
            )?;
        }
    }
    let mut taxes_changed = false;
    if let Some(rate) = edit.tax_rate {
        note.tax_rate = rate;
        taxes_changed = true;
    }
    if let Some(rate) = edit.tax2_rate {
        note.tax2_rate = rate;
        taxes_changed = true;
    }
    if let Some(compound) = edit.tax2_compound {
        note.tax2_compound = compound;
        taxes_changed = true;
    }
    if taxes_changed || amount_changed {
        let items = items(tx, id)?;
        let totals = rules::totals_for(&note, &items, None, d)?;
        note.subtotal = totals.subtotal;
        note.tax_amount = totals.tax_amount;
        note.tax2_amount = totals.tax2_amount;
        note.total_amount = totals.total_amount;
        note.amount = totals.total_amount;
    }
    // The credit notes of the bill together stay within its total.
    let others = credited_amount(tx, inv.id)?.sub(before.total_amount)?;
    let room = inv.total_amount.round_to(d)?.sub(others)?;
    if note.total_amount > room {
        return Err(over_amount());
    }
    note.updated_at = tx.now();
    tx.execute(
        "UPDATE credit_notes SET amount = ?1, reason = ?2, tax_rate = ?3, tax2_rate = ?4,
           tax2_compound = ?5, subtotal = ?6, tax_amount = ?7, tax2_amount = ?8, total_amount = ?9,
           updated_at = ?10 WHERE id = ?11",
        params![
            note.amount,
            note.reason,
            note.tax_rate,
            note.tax2_rate,
            note.tax2_compound,
            note.subtotal,
            note.tax_amount,
            note.tax2_amount,
            note.total_amount,
            note.updated_at,
            id
        ],
    )?;
    let after = get(tx, id)?;
    tx.log(
        Change::updated("credit_note", id, &after.credit_number)
            .before(&before)
            .after(&after),
    )?;
    view_of(tx, &after, &inv)
}

pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let (note, _inv) = visible(tx, user, id)?;
    if note.status != "draft" {
        return Err(Error::conflict(
            "An issued credit note cannot be deleted.",
        ));
    }
    tx.execute(
        "DELETE FROM credit_note_items WHERE credit_note_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM credit_notes WHERE id = ?1", [id])?;
    tx.log(Change::deleted("credit_note", id, &note.credit_number).before(&note))?;
    Ok(())
}

/// Parse an amount value from a JSON body.
pub fn amount_from_json(value: &serde_json::Value) -> Result<Dec4> {
    money_field("amount", value)
}
