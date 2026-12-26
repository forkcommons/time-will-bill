//! Changing a bill: its header, its lines, and the hours, costs, fees, expenses and goods on it.
//! Amounts change on a draft only. A bill that went out changes only in its texts and due date,
//! when the person confirms, and the change is logged.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Change, Date, Dec4, Error, Reader, Result, Tx, User};
use twb_prices::costlines;

use crate::create::{self, NewLine};
use crate::hours;
use crate::math::Status;
use crate::store::{self, Invoice, Item};

/// What can be changed on the bill itself. A field left out stays; an empty text clears it.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct HeaderChange {
    pub client_name: Option<String>,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub buyer_reference: Option<String>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub due_date: Option<Date>,
    pub issue_date: Option<Date>,
    pub project_id: Option<i64>,
    pub currency_code: Option<String>,
    pub tax_rate: Option<Dec4>,
    /// `null` or left out: no change; `tax2_none` takes the second tax off.
    pub tax2_rate: Option<Dec4>,
    pub tax2_none: bool,
    pub tax2_compound: Option<bool>,
    pub discount_percent: Option<Dec4>,
    pub discount_amount: Option<Dec4>,
    pub vat_category: Option<String>,
    pub vat_exemption_reason: Option<String>,
    pub vat_exemption_code: Option<String>,
    pub cig: Option<String>,
    pub cup: Option<String>,
    pub billing_entity_id: Option<i64>,
    pub payment_account_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    pub invoice_number: Option<String>,
    pub printed_number: Option<String>,
    pub attach_receipts: Option<bool>,
    pub attach_bills: Option<bool>,
    /// The person knows the bill already went out.
    pub confirm_change: bool,
}

impl HeaderChange {
    /// Something that would change what is owed or whom it is billed to.
    fn changes_money(&self, inv: &Invoice) -> bool {
        let differs = |new: Option<Dec4>, old: Dec4| new.is_some_and(|v| v != old);
        self.issue_date.is_some_and(|d| d != inv.issue_date)
            || self.project_id.is_some_and(|p| Some(p) != inv.project_id)
            || self
                .currency_code
                .as_deref()
                .is_some_and(|c| !c.eq_ignore_ascii_case(&inv.currency_code))
            || differs(self.tax_rate, inv.tax_rate)
            || self.tax2_rate.is_some_and(|v| Some(v) != inv.tax2_rate)
            || (self.tax2_none && inv.tax2_rate.is_some())
            || self.tax2_compound.is_some_and(|v| v != inv.tax2_compound)
            || differs(self.discount_percent, inv.discount_percent)
            || differs(self.discount_amount, inv.discount_amount)
            || self.vat_category.is_some()
            || self.billing_entity_id.is_some()
            || self.client_entity_id.is_some()
            || self.invoice_number.is_some()
            || self.printed_number.is_some()
    }
}

fn text(change: &Option<String>, old: &Option<String>) -> Option<String> {
    match change {
        None => old.clone(),
        Some(v) if v.trim().is_empty() => None,
        Some(v) => Some(v.trim().to_owned()),
    }
}

pub fn update_header(tx: &Tx, user: &User, id: i64, change: &HeaderChange) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    let status = before.status();
    if status == Status::Cancelled {
        return Err(Error::conflict("A cancelled invoice cannot be changed."));
    }
    if status != Status::Draft {
        if change.changes_money(&before) {
            return Err(Error::conflict(
                "This invoice already went out. Its amounts and parties cannot change: correct it instead.",
            )
            .with("reason", "locked"));
        }
        if !change.confirm_change {
            return Err(Error::conflict(
                "This invoice already went out. Confirm that you want to change it.",
            )
            .with("reason", "confirm_change"));
        }
    }
    let mut inv = before.clone();
    if let Some(name) = &change.client_name {
        if name.trim().is_empty() {
            return Err(Error::field("client_name", "Enter the client's name."));
        }
        inv.client_name = name.trim().to_owned();
    }
    inv.client_email = text(&change.client_email, &inv.client_email);
    inv.client_address = text(&change.client_address, &inv.client_address);
    inv.buyer_reference = text(&change.buyer_reference, &inv.buyer_reference);
    inv.notes = text(&change.notes, &inv.notes);
    inv.terms = text(&change.terms, &inv.terms);
    inv.vat_exemption_reason = text(&change.vat_exemption_reason, &inv.vat_exemption_reason);
    inv.vat_exemption_code = text(&change.vat_exemption_code, &inv.vat_exemption_code);
    inv.cig = text(&change.cig, &inv.cig);
    inv.cup = text(&change.cup, &inv.cup);
    if change.vat_category.is_some() {
        inv.vat_category = create::vat_category(change.vat_category.as_deref())?;
    }
    if let Some(d) = change.issue_date {
        inv.issue_date = d;
    }
    if let Some(d) = change.due_date {
        inv.due_date = d;
    }
    if inv.due_date < inv.issue_date {
        return Err(Error::field(
            "due_date",
            "The due date is before the issue date",
        ));
    }
    if let Some(project) = change.project_id {
        create::check_project(tx, user, inv.client_id, project)?;
        inv.project_id = Some(project);
    }
    create::check_rate("tax_rate", change.tax_rate)?;
    create::check_rate("tax2_rate", change.tax2_rate)?;
    if let Some(rate) = change.tax_rate {
        inv.tax_rate = rate;
    }
    if change.tax2_none {
        inv.tax2_rate = None;
    } else if change.tax2_rate.is_some() {
        inv.tax2_rate = change.tax2_rate;
    }
    if let Some(c) = change.tax2_compound {
        inv.tax2_compound = c;
    }
    if let Some(p) = change.discount_percent {
        if p.is_negative() || p > Dec4::from_int(100)? {
            return Err(Error::field(
                "discount_percent",
                "The discount must be from 0 to 100 percent.",
            ));
        }
        inv.discount_percent = p;
    }
    if let Some(a) = change.discount_amount {
        if a.is_negative() {
            return Err(Error::field(
                "discount_amount",
                "The discount cannot be below 0.",
            ));
        }
        inv.discount_amount = a;
    }
    if let Some(code) = &change.currency_code {
        inv.currency_code = create::currency(code)?;
    }
    if let Some(b) = change.attach_receipts {
        inv.attach_receipts = b;
    }
    if let Some(b) = change.attach_bills {
        inv.attach_bills = b;
    }

    // From, payment account, Bill to.
    if change.billing_entity_id.is_some() || change.payment_account_id.is_some() {
        if status != Status::Draft && change.billing_entity_id.is_some() {
            return Err(Error::conflict(
                "The sender of a sent invoice cannot change.",
            ));
        }
        let entity = change.billing_entity_id.or(inv.billing_entity_id);
        let account = change.payment_account_id.or_else(|| {
            (entity == inv.billing_entity_id)
                .then_some(inv.payment_account_id)
                .flatten()
        });
        let from = twb_entities::forms::resolve_from_form(tx, entity, account, &inv.currency_code)?;
        if let Some(problem) = from.error {
            return Err(Error::field("billing_entity_id", problem));
        }
        let seller =
            twb_entities::forms::apply_to_invoice(from.entity.as_ref(), from.account.as_ref());
        inv.payment_account_id = seller.payment_account_id;
        inv.payment_details_text = seller.payment_details_text;
        if status == Status::Draft {
            inv.billing_entity_id = seller.billing_entity_id;
            inv.seller_snapshot = seller
                .seller_snapshot
                .as_ref()
                .map(twb_core::serde_json::to_string)
                .transpose()?;
        }
    }
    if let Some(entity) = change.client_entity_id {
        inv.buyer_snapshot = Some(create::buyer(tx, inv.client_id, entity)?.to_string());
        inv.client_entity_id = Some(entity);
    }
    if let Some(number) = change.invoice_number.as_deref().map(str::trim)
        && number != inv.invoice_number
    {
        if number.is_empty() {
            return Err(Error::field("invoice_number", "Enter a number."));
        }
        create::check_free(tx, number, Some(id))?;
        inv.invoice_number = number.to_owned();
    }
    if change.printed_number.is_some() {
        let mut number = create::number_of(&inv);
        twb_entities::numbering::apply_printed_from_form(
            &mut number,
            change.printed_number.as_deref(),
            before.printed_number.as_deref(),
        );
        inv.printed_number = number.printed_number;
        inv.printed_number_edited = number.printed_number_edited;
    }

    tx.execute(
        "UPDATE invoices SET client_name=?1, client_email=?2, client_address=?3, buyer_reference=?4,
           notes=?5, terms=?6, vat_category=?7, vat_exemption_reason=?8, vat_exemption_code=?9, cig=?10,
           cup=?11, issue_date=?12, due_date=?13, project_id=?14, tax_rate=?15, tax2_rate=?16,
           tax2_compound=?17, discount_percent=?18, discount_amount=?19, currency_code=?20,
           attach_receipts=?21, attach_bills=?22, billing_entity_id=?23, payment_account_id=?24,
           payment_details_text=?25, seller_snapshot=?26, client_entity_id=?27, buyer_snapshot=?28,
           invoice_number=?29, printed_number=?30, printed_number_edited=?31 WHERE id=?32",
        params![
            inv.client_name,
            inv.client_email,
            inv.client_address,
            inv.buyer_reference,
            inv.notes,
            inv.terms,
            inv.vat_category,
            inv.vat_exemption_reason,
            inv.vat_exemption_code,
            inv.cig,
            inv.cup,
            inv.issue_date,
            inv.due_date,
            inv.project_id,
            inv.tax_rate,
            inv.tax2_rate,
            inv.tax2_compound,
            inv.discount_percent,
            inv.discount_amount,
            inv.currency_code,
            inv.attach_receipts,
            inv.attach_bills,
            inv.billing_entity_id,
            inv.payment_account_id,
            inv.payment_details_text,
            inv.seller_snapshot,
            inv.client_entity_id,
            inv.buyer_snapshot,
            inv.invoice_number,
            inv.printed_number,
            inv.printed_number_edited,
            id
        ],
    )?;
    if inv.currency_code != before.currency_code {
        for good in twb_prices::goods::list(tx, None, Some(id), false)? {
            if good.project_id.is_none() {
                twb_prices::goods::sync_currency(tx, id)?;
                break;
            }
        }
    }
    let mut after = crate::calc::recalculate(tx, id)?;
    // A due date moved into the future takes the overdue mark back.
    if after.status() == Status::Overdue && after.due_date >= tx.today()? {
        tx.execute("UPDATE invoices SET status = 'sent' WHERE id = ?1", [id])?;
        after = store::get(tx, id)?;
    }
    let mut log = Change::updated("invoice", id, &after.invoice_number)
        .before(&before)
        .after(&after);
    if status != Status::Draft {
        log = log.describe("Changed after the invoice went out");
    }
    tx.log(log)?;
    store::announce(tx, "invoice.updated", &after)?;
    Ok(after)
}

/// A draft the person may change.
fn draft(tx: &Tx, id: i64) -> Result<Invoice> {
    let inv = store::get(tx, id)?;
    store::require_draft(&inv)?;
    Ok(inv)
}

/// Works the sums out again, logs and announces a change of the lines.
pub(crate) fn finished(tx: &Tx, id: i64, before: &Invoice, what: &str) -> Result<Invoice> {
    let inv = crate::calc::recalculate(tx, id)?;
    tx.log(
        Change::updated("invoice", id, &inv.invoice_number)
            .describe(what)
            .before(before)
            .after(&inv),
    )?;
    store::announce(tx, "invoice.updated", &inv)?;
    Ok(inv)
}

/// A change of one line.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct LineChange {
    pub description: Option<String>,
    pub quantity: Option<Dec4>,
    pub unit_price: Option<Dec4>,
    pub tax_rate: Option<Dec4>,
    /// The line takes the rate of the bill again.
    pub bill_tax_rate: bool,
    pub tax2_applies: Option<bool>,
    pub vat_category: Option<String>,
    pub discount_percent: Option<Dec4>,
    pub discount_amount: Option<Dec4>,
    /// New place in the list, from 0.
    pub position: Option<i64>,
    /// `Some(None)` takes the stock item off the line; left out: unchanged.
    #[serde(default, deserialize_with = "nullable_id")]
    #[ts(type = "number | null")]
    pub stock_item_id: Option<Option<i64>>,
    /// `Some(None)` takes the warehouse off the line; left out: unchanged.
    #[serde(default, deserialize_with = "nullable_id")]
    #[ts(type = "number | null")]
    pub warehouse_id: Option<Option<i64>>,
}

/// A field that is left out (`None`), null (`Some(None)`) or a number (`Some(Some(id))`).
fn nullable_id<'de, D>(deserializer: D) -> std::result::Result<Option<Option<i64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<i64>::deserialize(deserializer)?))
}

fn apply_line(item: &mut Item, change: &LineChange) -> Result<()> {
    let marks = matches!(item.kind.as_str(), "time" | "cost");
    if let Some(d) = &change.description {
        let d = d.replace("\r\n", "\n").trim().to_owned();
        if d.is_empty() {
            return Err(Error::field("description", "Enter a description."));
        }
        let d: String = d.chars().take(500).collect();
        item.description_edited |= marks && d != item.description;
        item.description = d;
    }
    if let Some(q) = change.quantity {
        if q.is_negative() {
            return Err(Error::field("quantity", "The quantity cannot be below 0."));
        }
        item.quantity_edited |= marks && q != item.quantity;
        item.quantity = q;
    }
    if let Some(p) = change.unit_price {
        item.price_edited |= marks && p != item.unit_price;
        item.unit_price = p;
    }
    create::check_rate("tax_rate", change.tax_rate)?;
    if change.bill_tax_rate {
        item.tax_rate = None;
    } else if change.tax_rate.is_some() {
        item.tax_rate = change.tax_rate;
    }
    if let Some(v) = change.tax2_applies {
        item.tax2_applies = v;
    }
    if change.vat_category.is_some() {
        item.vat_category = create::vat_category(change.vat_category.as_deref())?;
    }
    if let Some(p) = change.discount_percent {
        if p.is_negative() || p > Dec4::from_int(100)? {
            return Err(Error::field(
                "discount_percent",
                "The discount must be from 0 to 100 percent.",
            ));
        }
        item.discount_percent = p;
    }
    if let Some(a) = change.discount_amount {
        if a.is_negative() {
            return Err(Error::field(
                "discount_amount",
                "The discount cannot be below 0.",
            ));
        }
        item.discount_amount = a;
    }
    Ok(())
}

fn renumber(tx: &Tx, order: &[i64]) -> Result<()> {
    for (position, id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE invoice_items SET position = ?1 WHERE id = ?2",
            params![i64::try_from(position).unwrap_or(0), id],
        )?;
    }
    Ok(())
}

pub fn add_line(tx: &Tx, id: i64, line: &NewLine) -> Result<Invoice> {
    let before = draft(tx, id)?;
    // A line typed on the draft page is never below 0; a whole bill sent in may carry correction lines.
    if line.quantity.is_some_and(|q| q.is_negative()) {
        return Err(Error::field("quantity", "The quantity cannot be below 0."));
    }
    let mut item = create::line_row(id, store::next_position(tx, id)?, line)?;
    // An hours line typed without a price takes the rate of the project.
    if item.kind == "manual_hours" && line.unit_price.is_none() {
        let q = twb_prices::PriceQuery {
            user_id: before.created_by,
            project_id: before.project_id,
            client_id: Some(before.client_id),
            task_id: None,
            work_date: before.issue_date,
        };
        if let Some(rate) = twb_prices::entry_rate(tx, None, &q)? {
            item.unit_price = twb_prices::bill_rate(rate)?;
        }
    }
    store::insert_item(tx, &item, before.decimals())?;
    finished(tx, id, &before, "Line added")
}

/// The stock item and warehouse of a line of other items. Picking a stock item marks the line as a
/// stock item and, when its price is 0, takes the item's default price; clearing it clears the
/// warehouse too.
fn set_line_stock(
    tx: &Tx,
    item: &mut Item,
    stock: Option<i64>,
    warehouse: Option<i64>,
) -> Result<()> {
    if matches!(item.kind.as_str(), "time" | "manual_hours" | "cost") {
        return Err(Error::field("stock_item_id", "unknown"));
    }
    let mut warehouse = warehouse;
    let mut default_price = None;
    if let Some(id) = stock {
        let price: Option<Option<Dec4>> = tx
            .query_row(
                "SELECT default_price FROM stock_items WHERE id = ?1",
                [id],
                |x| x.get(0),
            )
            .map(Some)
            .unwrap_or(None);
        if price.is_none() {
            return Err(Error::field("stock_item_id", "unknown"));
        }
        default_price = price.flatten();
    } else {
        warehouse = None;
    }
    if let Some(id) = warehouse {
        let found: Option<i64> = tx
            .query_row("SELECT id FROM warehouses WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?;
        if found.is_none() {
            return Err(Error::field("warehouse_id", "unknown"));
        }
    }
    item.stock_item_id = stock;
    item.warehouse_id = warehouse;
    if let Some(price) = default_price
        && item.unit_price == Dec4::ZERO
    {
        item.unit_price = price;
    }
    Ok(())
}

pub fn update_line(
    tx: &Tx,
    id: i64,
    line: i64,
    change: &LineChange,
) -> Result<(Invoice, Vec<String>)> {
    let before = draft(tx, id)?;
    let mut item = store::item(tx, id, line)?;
    let old_quantity = item.quantity;
    apply_line(&mut item, change)?;
    let mut warnings = Vec::new();
    if change.stock_item_id.is_some() || change.warehouse_id.is_some() {
        let previous_stock = item.stock_item_id;
        let previous_warehouse = item.warehouse_id;
        let stock = change.stock_item_id.unwrap_or(previous_stock);
        let warehouse = change.warehouse_id.unwrap_or(previous_warehouse);
        set_line_stock(tx, &mut item, stock, warehouse)?;
        store::save_item(tx, &item, before.decimals())?;
        warnings.extend(twb_stock::reservations::sync_invoice_line_reservation(
            tx,
            id,
            line,
            &item.description,
            item.stock_item_id,
            item.warehouse_id,
            item.quantity,
            previous_stock,
            previous_warehouse,
            None,
        )?);
    } else {
        store::save_item(tx, &item, before.decimals())?;
        if item.quantity != old_quantity
            && (item.stock_item_id.is_some() || item.warehouse_id.is_some())
        {
            warnings.extend(twb_stock::reservations::sync_invoice_line_reservation(
                tx,
                id,
                line,
                &item.description,
                item.stock_item_id,
                item.warehouse_id,
                item.quantity,
                item.stock_item_id,
                item.warehouse_id,
                None,
            )?);
        }
    }
    if let Some(position) = change.position {
        let mut order: Vec<i64> = store::items(tx, id)?
            .iter()
            .map(|i| i.id)
            .filter(|i| *i != line)
            .collect();
        let at = usize::try_from(position).unwrap_or(0).min(order.len());
        order.insert(at, line);
        renumber(tx, &order)?;
    }
    let out = finished(tx, id, &before, "Line changed")?;
    Ok((out, warnings))
}

/// The same for a change made outside the lines (an expense or a good).
pub(crate) fn recalculated(tx: &Tx, id: i64, before: &Invoice, what: &str) -> Result<Invoice> {
    finished(tx, id, before, what)
}

/// Takes lines off a draft: their hours, costs and fees are free again.
fn drop_lines(tx: &Tx, id: i64, lines: &[i64]) -> Result<()> {
    let entries: Vec<i64> = hours::detach(tx, id, lines)?.into_keys().collect();
    hours::release_dropped(tx, id, &entries)?;
    for line in lines {
        costlines::release_line(tx, *line)?;
    }
    twb_prices::fees::release_lines(tx, lines)?;
    for line in lines {
        if let Ok(item) = store::item(tx, id, *line) {
            twb_stock::reservations::cancel_invoice_reservation(
                tx,
                id,
                item.stock_item_id,
                item.warehouse_id,
            )?;
        }
        tx.execute(
            "DELETE FROM invoice_items WHERE id = ?1 AND invoice_id = ?2",
            [*line, id],
        )?;
    }
    Ok(())
}

pub fn delete_line(tx: &Tx, id: i64, line: i64) -> Result<Invoice> {
    let before = draft(tx, id)?;
    store::item(tx, id, line)?;
    drop_lines(tx, id, &[line])?;
    finished(tx, id, &before, "Line removed")
}

/// One line of a replace-all list.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct ItemInput {
    /// A line that is there; without it a new line.
    pub id: Option<i64>,
    pub description: String,
    pub quantity: Option<Dec4>,
    pub unit_price: Option<Dec4>,
    pub tax_rate: Option<Dec4>,
    pub tax2_applies: Option<bool>,
    pub vat_category: Option<String>,
    pub discount_percent: Option<Dec4>,
    pub discount_amount: Option<Dec4>,
    /// Time entries a new line bills.
    pub time_entry_ids: Vec<i64>,
}

/// Replaces all lines of a draft with this list (old `PUT /invoices/{id}/items`).
pub fn set_items(tx: &Tx, user: &User, id: i64, items: &[ItemInput]) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let old: BTreeMap<i64, Item> = store::items(tx, id)?
        .into_iter()
        .map(|i| (i.id, i))
        .collect();
    let mut kept = BTreeSet::new();
    for input in items {
        if let Some(line) = input.id {
            if !old.contains_key(&line) {
                return Err(Error::not_found("Line not found."));
            }
            if !kept.insert(line) {
                return Err(Error::field("items", "A line id appears more than once"));
            }
        }
    }
    let gone: Vec<i64> = old.keys().copied().filter(|i| !kept.contains(i)).collect();
    drop_lines(tx, id, &gone)?;
    let d = before.decimals();
    let mut order = Vec::new();
    for (position, input) in items.iter().enumerate() {
        let position = i64::try_from(position).unwrap_or(0);
        if let Some(line) = input.id {
            let mut item = old[&line].clone();
            apply_line(
                &mut item,
                &LineChange {
                    description: Some(input.description.clone()),
                    // Replacing all lines takes a correction line below 0, as sending a bill does.
                    quantity: input.quantity.filter(|q| !q.is_negative()),
                    unit_price: input.unit_price,
                    tax_rate: input.tax_rate,
                    bill_tax_rate: input.tax_rate.is_none(),
                    tax2_applies: input.tax2_applies,
                    vat_category: input.vat_category.clone(),
                    discount_percent: input.discount_percent,
                    discount_amount: input.discount_amount,
                    position: None,
                    stock_item_id: None,
                    warehouse_id: None,
                },
            )?;
            if let Some(q) = input.quantity.filter(|q| q.is_negative()) {
                item.quantity_edited |=
                    matches!(item.kind.as_str(), "time" | "cost") && q != item.quantity;
                item.quantity = q;
            }
            let was_quantity = old[&line].quantity;
            item.position = position;
            store::save_item(tx, &item, d)?;
            if item.stock_item_id.is_some() && item.quantity != was_quantity {
                twb_stock::reservations::sync_invoice_line_reservation(
                    tx,
                    id,
                    line,
                    &item.description,
                    item.stock_item_id,
                    item.warehouse_id,
                    item.quantity,
                    None,
                    None,
                    Some(user.id),
                )?;
            }
            order.push(line);
            continue;
        }
        let mut item = create::line_row(
            id,
            position,
            &NewLine {
                description: input.description.clone(),
                quantity: input.quantity,
                unit_price: input.unit_price,
                tax_rate: input.tax_rate,
                tax2_applies: input.tax2_applies,
                vat_category: input.vat_category.clone(),
                discount_percent: input.discount_percent,
                discount_amount: input.discount_amount,
                kind: None,
            },
        )?;
        let mut entry_ids = input.time_entry_ids.clone();
        entry_ids.sort_unstable();
        entry_ids.dedup();
        let mut billed = Vec::new();
        if !entry_ids.is_empty() {
            let reach: BTreeSet<i64> = hours::unbilled(tx, &hours::reach_of(tx, user, &before)?)?
                .into_iter()
                .map(|e| e.id)
                .collect();
            let refused: Vec<i64> = entry_ids
                .iter()
                .copied()
                .filter(|e| !reach.contains(e))
                .collect();
            if !refused.is_empty() {
                return Err(hours::refused(tx, &refused)?);
            }
            let keep = hours::linked(tx, id, false)?;
            billed =
                twb_prices::prepaid::process(tx, before.client_id, &entry_ids, Some(id), &keep)?;
            item.kind = "time".into();
            item.time_entry_ids = Some(hours::ids_text(&entry_ids));
        }
        let line = store::insert_item(tx, &item, d)?;
        for p in billed {
            let (on, linked) = if p.billable_hours.is_zero() {
                (None, p.prepaid_hours)
            } else {
                (Some(line), p.billable_hours)
            };
            hours::link(tx, id, on, p.entry_id, linked, user.id)?;
        }
        order.push(line);
    }
    renumber(tx, &order)?;
    finished(tx, id, &before, "Lines replaced")
}

/// Puts unbilled project costs on a draft, one line per cost, per category or one for all.
pub fn add_costs(
    tx: &Tx,
    user: &User,
    id: i64,
    cost_ids: &[i64],
    layout: Option<&str>,
) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let layout_name = layout
        .map(str::to_owned)
        .or_else(|| before.costs_layout.clone())
        .unwrap_or_default();
    let layout = costlines::Layout::parse(&layout_name).unwrap_or(costlines::Layout::ByCost);
    let reach = hours::reach_of(tx, user, &before)?;
    let mut costs = Vec::new();
    let wanted: BTreeSet<i64> = cost_ids.iter().copied().collect();
    for cost_id in wanted {
        let cost = twb_prices::projectcosts::get(tx, cost_id)?;
        if !reach.project_ids.contains(&cost.project_id) {
            return Err(Error::not_found("Project cost not found"));
        }
        if !cost.billable || cost.invoiced {
            return Err(Error::conflict(
                "A cost is not billable or is already on a bill.",
            ));
        }
        if !cost
            .currency_code
            .eq_ignore_ascii_case(&before.currency_code)
        {
            return Err(Error::conflict(format!(
                "A cost in {} cannot go on a bill in {}.",
                cost.currency_code, before.currency_code
            )));
        }
        costs.push(cost);
    }
    let first = store::next_position(tx, id)?;
    for (position, planned) in (first..).zip(costlines::plan_lines(&costs, layout)?) {
        let mut item = store::blank_item(id, position);
        item.description = planned.description;
        item.quantity = Dec4::from_int(1)?;
        item.unit_price = planned.unit_price;
        item.kind = "cost".into();
        let line = store::insert_item(tx, &item, before.decimals())?;
        costlines::bill(tx, id, line, &planned.cost_ids)?;
    }
    tx.execute(
        "UPDATE invoices SET costs_layout = ?1 WHERE id = ?2",
        params![layout.as_str(), id],
    )?;
    finished(tx, id, &before, "Costs added")
}

/// Builds the cost lines of a draft again in another layout, from the same costs. With `keep_edited`
/// a line changed by hand stays, with its costs; the new lines take the place of the first one.
pub fn regroup_costs(
    tx: &Tx,
    user: &User,
    id: i64,
    layout: &str,
    keep_edited: bool,
) -> Result<Invoice> {
    let before = draft(tx, id)?;
    if costlines::Layout::parse(layout).is_none() {
        return Err(Error::field(
            "costs_layout",
            "Choose how to show the costs.",
        ));
    }
    let by_line = costlines::by_line(tx, id)?;
    let items = store::items(tx, id)?;
    let rebuilt: Vec<i64> = items
        .iter()
        .filter(|i| by_line.contains_key(&i.id))
        .filter(|i| !(keep_edited && (i.description_edited || i.quantity_edited || i.price_edited)))
        .map(|i| i.id)
        .collect();
    let mut cost_ids = Vec::new();
    for line in &rebuilt {
        cost_ids.extend(by_line[line].iter().map(|c| c.id));
    }
    let kept: Vec<i64> = items
        .iter()
        .map(|i| i.id)
        .filter(|i| !rebuilt.contains(i))
        .collect();
    let at = items
        .iter()
        .position(|i| rebuilt.contains(&i.id))
        .unwrap_or(kept.len());
    costlines::release(tx, id, &cost_ids)?;
    for line in &rebuilt {
        tx.execute("DELETE FROM invoice_items WHERE id = ?1", [line])?;
    }
    add_costs(tx, user, id, &cost_ids, Some(layout))?;
    let mut order = kept.clone();
    let new: Vec<i64> = store::items(tx, id)?
        .iter()
        .map(|i| i.id)
        .filter(|i| !kept.contains(i))
        .collect();
    let at = at.min(order.len());
    order.splice(at..at, new);
    renumber(tx, &order)?;
    finished(tx, id, &before, "Costs regrouped")
}

/// Takes costs off a draft; their lines go down or go.
pub fn remove_costs(tx: &Tx, id: i64, cost_ids: &[i64]) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let removed = costlines::release(tx, id, cost_ids)?;
    let layout = before
        .costs_layout
        .as_deref()
        .and_then(costlines::Layout::parse)
        .unwrap_or(costlines::Layout::ByCost);
    let by_line = costlines::by_line(tx, id)?;
    for (line, money) in removed {
        let mut item = store::item(tx, id, line)?;
        let state = costlines::LineState {
            description: item.description.clone(),
            quantity: item.quantity,
            unit_price: item.unit_price,
            description_edited: item.description_edited,
            quantity_edited: item.quantity_edited,
            price_edited: item.price_edited,
        };
        let costs = by_line.get(&line).map(Vec::as_slice).unwrap_or_default();
        match costlines::refresh_line(&state, costs, money, layout)? {
            Some(new) => {
                item.description = new.description;
                item.quantity = new.quantity;
                item.unit_price = new.unit_price;
                store::save_item(tx, &item, before.decimals())?;
            }
            None => {
                tx.execute("DELETE FROM invoice_items WHERE id = ?1", [line])?;
            }
        }
    }
    finished(tx, id, &before, "Costs removed")
}

/// Puts fixed fees of the projects on a draft, one line each.
pub fn add_fees(tx: &Tx, user: &User, id: i64, fee_ids: &[i64]) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let reach = hours::reach_of(tx, user, &before)?;
    let fees = twb_prices::fees::check_for_bill(tx, id, fee_ids)?;
    let first = store::next_position(tx, id)?;
    for (position, (fee, description)) in (first..).zip(fees) {
        if !reach.project_ids.contains(&fee.project_id) {
            return Err(Error::not_found("Fee not found."));
        }
        let mut item = store::blank_item(id, position);
        item.description = description;
        item.quantity = Dec4::from_int(1)?;
        item.unit_price = fee.amount;
        let line = store::insert_item(tx, &item, before.decimals())?;
        twb_prices::fees::bill(tx, fee.id, id, line)?;
    }
    finished(tx, id, &before, "Fees added")
}

/// The expenses a draft may take: billable, not on a bill, of its projects or client.
pub fn open_expenses(
    r: &Reader,
    user: &User,
    inv: &Invoice,
) -> Result<Vec<twb_expenses::store::Expense>> {
    let reach = hours::reach_of(r, user, inv)?;
    let found = twb_expenses::invoice::expenses_query(
        r,
        &twb_expenses::invoice::ExpenseQuery {
            project_ids: reach.project_ids,
            start: None,
            end: None,
            client_id: Some(inv.client_id),
            client_entries: reach.client_entries.is_some(),
            invoice_id: None,
            keep_own: false,
        },
    )?;
    Ok(found)
}

pub fn add_expenses(tx: &Tx, user: &User, id: i64, expense_ids: &[i64]) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let open: BTreeMap<i64, twb_expenses::store::Expense> = open_expenses(tx, user, &before)?
        .into_iter()
        .filter(|e| e.billable && e.invoice_id.is_none())
        .map(|e| (e.id, e))
        .collect();
    for expense in expense_ids {
        let Some(e) = open.get(expense) else {
            return Err(Error::conflict("This expense cannot be billed here."));
        };
        if !e.currency_code.eq_ignore_ascii_case(&before.currency_code) {
            return Err(Error::conflict(format!(
                "An expense in {} cannot go on a bill in {}.",
                e.currency_code, before.currency_code
            )));
        }
        twb_expenses::invoice::mark_as_invoiced(tx, *expense, id)?;
    }
    finished(tx, id, &before, "Expenses added")
}

pub fn remove_expense(tx: &Tx, id: i64, expense: i64) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let on: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM expenses WHERE id = ?1 AND invoice_id = ?2)",
        [expense, id],
        |x| x.get(0),
    )?;
    if !on {
        return Err(Error::not_found("This expense is not on the invoice."));
    }
    twb_expenses::invoice::unmark_as_invoiced(tx, expense)?;
    finished(tx, id, &before, "Expense removed")
}

/// Goods of the draft's projects, moved onto it.
pub fn add_goods(tx: &Tx, user: &User, id: i64, good_ids: &[i64]) -> Result<Invoice> {
    let before = draft(tx, id)?;
    let reach = hours::reach_of(tx, user, &before)?;
    let (_, skipped) = twb_prices::goods::add_to_bill(tx, id, &reach.project_ids, good_ids)?;
    if skipped > 0 {
        return Err(Error::conflict(
            "Some of these goods cannot go on this bill.",
        ));
    }
    finished(tx, id, &before, "Goods added")
}

/// A good typed straight onto the draft.
pub fn new_good(
    tx: &Tx,
    user: &User,
    id: i64,
    input: &twb_prices::goods::GoodInput,
) -> Result<Invoice> {
    let before = draft(tx, id)?;
    twb_prices::goods::create(
        tx,
        input,
        &twb_prices::goods::Place {
            project_id: None,
            invoice_id: Some(id),
            currency_code: before.currency_code.clone(),
            created_by: user.id,
            stock_item_id: None,
        },
    )?;
    finished(tx, id, &before, "Goods added")
}

pub fn remove_good(tx: &Tx, id: i64, good: i64) -> Result<Invoice> {
    let before = draft(tx, id)?;
    if twb_prices::goods::get(tx, good)?.invoice_id != Some(id) {
        return Err(Error::not_found("These goods are not on the invoice."));
    }
    twb_prices::goods::remove_from_bill(tx, good)?;
    finished(tx, id, &before, "Goods removed")
}

/// What could still go on a draft.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Addable {
    pub entries: Vec<hours::BillEntry>,
    /// Entries of the period that were logged after the draft was made.
    pub new_entry_ids: Vec<i64>,
    pub costs: Vec<twb_prices::projectcosts::ProjectCost>,
    pub fees: Vec<twb_prices::fees::Fee>,
    pub expenses: Vec<twb_expenses::store::Expense>,
    pub goods: Vec<twb_prices::goods::Good>,
}

pub fn addable(r: &Reader, user: &User, id: i64) -> Result<Addable> {
    let inv = store::get(r, id)?;
    store::require_draft(&inv)?;
    let reach = hours::reach_of(r, user, &inv)?;
    let mut costs = Vec::new();
    let mut goods = Vec::new();
    for project in &reach.project_ids {
        costs.extend(
            twb_prices::projectcosts::unbilled(r, *project)?
                .into_iter()
                .filter(|c| c.currency_code.eq_ignore_ascii_case(&inv.currency_code)),
        );
        goods.extend(
            twb_prices::goods::list(r, Some(*project), None, true)?
                .into_iter()
                .filter(|g| {
                    g.invoice_id.is_none()
                        && g.currency_code.eq_ignore_ascii_case(&inv.currency_code)
                }),
        );
    }
    Ok(Addable {
        entries: hours::unbilled(r, &reach)?,
        new_entry_ids: hours::new_entries(r, user, &inv)?
            .iter()
            .map(|e| e.id)
            .collect(),
        costs,
        fees: twb_prices::fees::unbilled(r, &reach.project_ids, None)?,
        expenses: open_expenses(r, user, &inv)?
            .into_iter()
            .filter(|e| {
                e.invoice_id.is_none() && e.currency_code.eq_ignore_ascii_case(&inv.currency_code)
            })
            .collect(),
        goods,
    })
}
