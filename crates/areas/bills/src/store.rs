//! The rows of a bill: reading, who may see it, writing back.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Audience, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::math::Status;

/// One bill, as stored.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Invoice {
    pub id: i64,
    pub invoice_number: String,
    pub printed_number: Option<String>,
    pub printed_number_edited: bool,
    pub project_id: Option<i64>,
    pub client_id: i64,
    pub client_name: String,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub client_entity_id: Option<i64>,
    pub buyer_reference: Option<String>,
    pub quote_id: Option<i64>,
    pub recurring_invoice_id: Option<i64>,
    pub issue_date: Date,
    pub due_date: Date,
    pub status: String,
    pub subtotal: Dec4,
    pub tax_rate: Dec4,
    pub tax_amount: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
    pub amount_paid: Dec4,
    pub payment_status: String,
    pub payment_date: Option<Date>,
    pub payment_method: Option<String>,
    pub payment_reference: Option<String>,
    pub payment_notes: Option<String>,
    pub late_fee_amount: Dec4,
    pub discount_percent: Dec4,
    pub discount_amount: Dec4,
    pub currency_code: String,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub vat_category: Option<String>,
    pub vat_exemption_reason: Option<String>,
    pub vat_exemption_code: Option<String>,
    pub cig: Option<String>,
    pub cup: Option<String>,
    pub template_id: Option<i64>,
    pub pdf_template_ref: Option<String>,
    pub reminder_policy_id: Option<i64>,
    pub billing_entity_id: Option<i64>,
    pub payment_account_id: Option<i64>,
    pub payment_details_text: Option<String>,
    pub number_series_id: Option<i64>,
    pub period_start: Option<Date>,
    pub period_end: Option<Date>,
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
    pub costs_layout: Option<String>,
    pub attach_receipts: bool,
    pub attach_bills: bool,
    pub written_off_date: Option<Date>,
    pub written_off_reason: Option<String>,
    pub written_off_from: Option<String>,
    pub cancel_reason: Option<String>,
    /// The cancelled bill this one replaces.
    pub reissue_of_id: Option<i64>,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// JSON of the seller and the buyer as printed.
    #[serde(skip)]
    #[ts(skip)]
    pub seller_snapshot: Option<String>,
    #[serde(skip)]
    #[ts(skip)]
    pub buyer_snapshot: Option<String>,
}

impl Invoice {
    pub fn status(&self) -> Status {
        Status::parse(&self.status).unwrap_or(Status::Draft)
    }

    pub fn is_draft(&self) -> bool {
        self.status() == Status::Draft
    }

    /// The number the client sees.
    pub fn display_number(&self) -> &str {
        match self.printed_number.as_deref() {
            Some(p) if !p.is_empty() => p,
            _ => &self.invoice_number,
        }
    }

    /// Decimals of the currency of the bill.
    pub fn decimals(&self) -> u32 {
        twb_core::currency_decimals(&self.currency_code)
    }
}

/// One line of a bill.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Item {
    pub id: i64,
    pub invoice_id: i64,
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
    /// Comma separated ids of the time entries this line bills.
    pub time_entry_ids: Option<String>,
    /// `time`, `manual_hours`, `manual`, `cost`.
    pub kind: String,
    pub description_edited: bool,
    pub quantity_edited: bool,
    pub price_edited: bool,
    pub stock_item_id: Option<i64>,
    pub warehouse_id: Option<i64>,
}

impl Item {
    pub fn math(&self) -> crate::math::Item {
        crate::math::Item {
            quantity: self.quantity,
            unit_price: self.unit_price,
            discount_percent: self.discount_percent,
            discount_amount: self.discount_amount,
        }
    }

    pub fn edited(&self) -> bool {
        self.description_edited || self.quantity_edited || self.price_edited
    }

    pub fn entry_ids(&self) -> Vec<i64> {
        self.time_entry_ids
            .as_deref()
            .unwrap_or("")
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect()
    }
}

const INVOICE_COLUMNS: &str = "id, invoice_number, printed_number, printed_number_edited, project_id,
  client_id, client_name, client_email, client_address, client_entity_id, buyer_reference, quote_id,
  recurring_invoice_id, issue_date, due_date, status, subtotal, tax_rate, tax_amount, tax2_rate,
  tax2_compound, tax2_amount, total_amount, amount_paid, payment_status, payment_date, payment_method,
  payment_reference, payment_notes, late_fee_amount, discount_percent, discount_amount, currency_code,
  notes, terms, vat_category, vat_exemption_reason, vat_exemption_code, cig, cup, template_id,
  pdf_template_ref, reminder_policy_id, billing_entity_id, payment_account_id, payment_details_text,
  number_series_id, period_start, period_end, hours_layout, line_template, costs_layout,
  attach_receipts, attach_bills, written_off_date, written_off_reason, written_off_from, created_by,
  created_at, updated_at, seller_snapshot, buyer_snapshot, cancel_reason, reissue_of_id";

fn read_invoice(r: &Row) -> twb_core::rusqlite::Result<Invoice> {
    let zero = |v: Option<Dec4>| v.unwrap_or(Dec4::ZERO);
    Ok(Invoice {
        id: r.get(0)?,
        invoice_number: r.get(1)?,
        printed_number: r.get(2)?,
        printed_number_edited: r.get(3)?,
        project_id: r.get(4)?,
        client_id: r.get(5)?,
        client_name: r.get(6)?,
        client_email: r.get(7)?,
        client_address: r.get(8)?,
        client_entity_id: r.get(9)?,
        buyer_reference: r.get(10)?,
        quote_id: r.get(11)?,
        recurring_invoice_id: r.get(12)?,
        issue_date: r.get(13)?,
        due_date: r.get(14)?,
        status: r.get(15)?,
        subtotal: r.get(16)?,
        tax_rate: r.get(17)?,
        tax_amount: r.get(18)?,
        tax2_rate: r.get(19)?,
        tax2_compound: r.get(20)?,
        tax2_amount: r.get(21)?,
        total_amount: r.get(22)?,
        amount_paid: zero(r.get(23)?),
        payment_status: r.get(24)?,
        payment_date: r.get(25)?,
        payment_method: r.get(26)?,
        payment_reference: r.get(27)?,
        payment_notes: r.get(28)?,
        late_fee_amount: r.get(29)?,
        discount_percent: zero(r.get(30)?),
        discount_amount: zero(r.get(31)?),
        currency_code: r.get(32)?,
        notes: r.get(33)?,
        terms: r.get(34)?,
        vat_category: r.get(35)?,
        vat_exemption_reason: r.get(36)?,
        vat_exemption_code: r.get(37)?,
        cig: r.get(38)?,
        cup: r.get(39)?,
        template_id: r.get(40)?,
        pdf_template_ref: r.get(41)?,
        reminder_policy_id: r.get(42)?,
        billing_entity_id: r.get(43)?,
        payment_account_id: r.get(44)?,
        payment_details_text: r.get(45)?,
        number_series_id: r.get(46)?,
        period_start: r.get(47)?,
        period_end: r.get(48)?,
        hours_layout: r.get(49)?,
        line_template: r.get(50)?,
        costs_layout: r.get(51)?,
        attach_receipts: r.get(52)?,
        attach_bills: r.get(53)?,
        written_off_date: r.get(54)?,
        written_off_reason: r.get(55)?,
        written_off_from: r.get(56)?,
        created_by: r.get(57)?,
        created_at: r.get(58)?,
        updated_at: r.get(59)?,
        seller_snapshot: r.get(60)?,
        buyer_snapshot: r.get(61)?,
        cancel_reason: r.get(62)?,
        reissue_of_id: r.get(63)?,
    })
}

const ITEM_COLUMNS: &str =
    "id, invoice_id, description, quantity, unit_price, total_amount, tax_rate,
  tax2_applies, vat_category, discount_percent, discount_amount, position, time_entry_ids, kind,
  description_edited, quantity_edited, price_edited, stock_item_id, warehouse_id";

fn read_item(r: &Row) -> twb_core::rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        invoice_id: r.get(1)?,
        description: r.get(2)?,
        quantity: r.get(3)?,
        unit_price: r.get(4)?,
        total_amount: r.get(5)?,
        tax_rate: r.get(6)?,
        tax2_applies: r.get(7)?,
        vat_category: r.get(8)?,
        discount_percent: r.get::<_, Option<Dec4>>(9)?.unwrap_or(Dec4::ZERO),
        discount_amount: r.get::<_, Option<Dec4>>(10)?.unwrap_or(Dec4::ZERO),
        position: r.get::<_, Option<i64>>(11)?.unwrap_or(0),
        time_entry_ids: r.get(12)?,
        kind: r.get(13)?,
        description_edited: r.get(14)?,
        quantity_edited: r.get(15)?,
        price_edited: r.get(16)?,
        stock_item_id: r.get(17)?,
        warehouse_id: r.get(18)?,
    })
}

pub fn missing() -> Error {
    Error::not_found("Invoice not found")
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Invoice>> {
    Ok(r.query_row(
        &format!("SELECT {INVOICE_COLUMNS} FROM invoices WHERE id = ?1"),
        [id],
        read_invoice,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Invoice> {
    find(r, id)?.ok_or_else(missing)
}

/// An admin sees every bill, everybody else the bills they made (as the old program).
pub fn may_see(user: &User, inv: &Invoice) -> bool {
    user.is_admin || inv.created_by == user.id
}

/// The bill when this person may see it, else 404.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<Invoice> {
    match find(r, id)? {
        Some(inv) if may_see(user, &inv) => Ok(inv),
        _ => Err(missing()),
    }
}

/// The lines in print order.
pub fn items(r: &Reader, invoice: i64) -> Result<Vec<Item>> {
    let mut q = r.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM invoice_items WHERE invoice_id = ?1 ORDER BY position, id"
    ))?;
    let rows = q.query_map([invoice], read_item)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn item(r: &Reader, invoice: i64, id: i64) -> Result<Item> {
    r.query_row(
        &format!("SELECT {ITEM_COLUMNS} FROM invoice_items WHERE id = ?1 AND invoice_id = ?2"),
        params![id, invoice],
        read_item,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Line not found"))
}

/// The number after the last line.
pub fn next_position(r: &Reader, invoice: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT coalesce(max(position) + 1, 0) FROM invoice_items WHERE invoice_id = ?1",
        [invoice],
        |x| x.get(0),
    )?)
}

/// Writes a new line and returns its id. `total_amount` is worked out here.
pub fn insert_item(tx: &Tx, item: &Item, decimals: u32) -> Result<i64> {
    let total = crate::math::line_amount(&item.math(), decimals)?;
    tx.execute(
        "INSERT INTO invoice_items (invoice_id, description, quantity, unit_price, total_amount, tax_rate,
           tax2_applies, vat_category, discount_percent, discount_amount, position, time_entry_ids, kind,
           description_edited, quantity_edited, price_edited, stock_item_id, warehouse_id, is_stock_item,
           created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
        params![
            item.invoice_id,
            item.description,
            item.quantity,
            item.unit_price,
            total,
            item.tax_rate,
            item.tax2_applies,
            item.vat_category,
            item.discount_percent,
            item.discount_amount,
            item.position,
            item.time_entry_ids,
            item.kind,
            item.description_edited,
            item.quantity_edited,
            item.price_edited,
            item.stock_item_id,
            item.warehouse_id,
            item.stock_item_id.is_some(),
            tx.now()
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn save_item(tx: &Tx, item: &Item, decimals: u32) -> Result<()> {
    let total = crate::math::line_amount(&item.math(), decimals)?;
    tx.execute(
        "UPDATE invoice_items SET description = ?1, quantity = ?2, unit_price = ?3, total_amount = ?4,
           tax_rate = ?5, tax2_applies = ?6, vat_category = ?7, discount_percent = ?8, discount_amount = ?9,
           position = ?10, time_entry_ids = ?11, kind = ?12, description_edited = ?13,
           quantity_edited = ?14, price_edited = ?15, stock_item_id = ?16, warehouse_id = ?17,
           is_stock_item = ?18 WHERE id = ?19",
        params![
            item.description,
            item.quantity,
            item.unit_price,
            total,
            item.tax_rate,
            item.tax2_applies,
            item.vat_category,
            item.discount_percent,
            item.discount_amount,
            item.position,
            item.time_entry_ids,
            item.kind,
            item.description_edited,
            item.quantity_edited,
            item.price_edited,
            item.stock_item_id,
            item.warehouse_id,
            item.stock_item_id.is_some(),
            item.id
        ],
    )?;
    Ok(())
}

/// A line with nothing in it yet.
pub fn blank_item(invoice: i64, position: i64) -> Item {
    Item {
        id: 0,
        invoice_id: invoice,
        description: String::new(),
        quantity: Dec4::from_int(1).unwrap_or(Dec4::ZERO),
        unit_price: Dec4::ZERO,
        total_amount: Dec4::ZERO,
        tax_rate: None,
        tax2_applies: true,
        vat_category: None,
        discount_percent: Dec4::ZERO,
        discount_amount: Dec4::ZERO,
        position,
        time_entry_ids: None,
        kind: "manual".into(),
        description_edited: false,
        quantity_edited: false,
        price_edited: false,
        stock_item_id: None,
        warehouse_id: None,
    }
}

/// Who is told about a change of this bill: the person who made it and the admins.
pub fn audience(inv: &Invoice) -> Audience {
    Audience::new().user(inv.created_by)
}

/// Announces `name` for this bill.
pub fn announce(tx: &Tx, name: &str, inv: &Invoice) -> Result<()> {
    tx.event_for(
        name,
        twb_core::serde_json::json!({
            "id": inv.id,
            "invoice_id": inv.id,
            "invoice_number": inv.invoice_number,
            "client_id": inv.client_id,
            "project_id": inv.project_id,
            "status": inv.status,
        }),
        &audience(inv),
    )
}

pub fn touch(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE invoices SET updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}

/// The bills keep their numbers and lines when their project is deleted; their `project_id` is
/// cleared first (the old project delete did this). The `projects` area calls it inside its own
/// transaction through the registry `ProjectDelete` hook.
pub fn detach_project(tx: &Tx, project_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE invoices SET project_id = NULL, updated_at = ?1 WHERE project_id = ?2",
        params![tx.now(), project_id],
    )?;
    Ok(())
}

/// Only a draft takes changes to its lines.
pub fn require_draft(inv: &Invoice) -> Result<()> {
    if inv.is_draft() {
        Ok(())
    } else {
        Err(Error::conflict("Only a draft invoice can be changed.")
            .with("code_detail", "not_draft"))
    }
}
