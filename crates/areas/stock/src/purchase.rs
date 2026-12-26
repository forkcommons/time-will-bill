//! Purchase orders (`purchase_orders`, `purchase_order_items`): totals, sending, receiving into
//! stock, project cost on receive, cancel and delete.

use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx,
    User, currency_decimals,
};

use crate::movements::{MovementInput, record};
use crate::util::{announce, clean, today};

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct PurchaseOrderItem {
    pub id: i64,
    pub purchase_order_id: i64,
    pub stock_item_id: Option<i64>,
    pub supplier_stock_item_id: Option<i64>,
    pub description: String,
    pub supplier_sku: Option<String>,
    pub quantity_ordered: Dec4,
    pub quantity_received: Dec4,
    pub unit_cost: Dec4,
    pub line_total: Dec4,
    pub currency_code: String,
    pub warehouse_id: Option<i64>,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub stock_item_sku: Option<String>,
    pub stock_item_name: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct PurchaseOrder {
    pub id: i64,
    pub po_number: String,
    pub supplier_id: i64,
    pub project_id: Option<i64>,
    pub supplier_name: Option<String>,
    pub supplier_code: Option<String>,
    pub status: String,
    pub order_date: Date,
    pub expected_delivery_date: Option<Date>,
    pub received_date: Option<Date>,
    pub subtotal: Dec4,
    pub tax_amount: Dec4,
    pub shipping_cost: Dec4,
    pub total_amount: Dec4,
    pub currency_code: String,
    pub notes: Option<String>,
    pub internal_notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub created_by: i64,
    pub items: Vec<PurchaseOrderItem>,
}

const ORDER_COLUMNS: &str = "o.id, o.po_number, o.supplier_id, o.project_id, s.name, s.code, o.status, o.order_date,
    o.expected_delivery_date, o.received_date, o.subtotal, o.tax_amount, o.shipping_cost, o.total_amount,
    o.currency_code, o.notes, o.internal_notes, o.created_at, o.updated_at, o.created_by";

fn read_order(row: &Row) -> twb_core::rusqlite::Result<PurchaseOrder> {
    Ok(PurchaseOrder {
        id: row.get(0)?,
        po_number: row.get(1)?,
        supplier_id: row.get(2)?,
        project_id: row.get(3)?,
        supplier_name: row.get(4)?,
        supplier_code: row.get(5)?,
        status: row.get(6)?,
        order_date: row.get(7)?,
        expected_delivery_date: row.get(8)?,
        received_date: row.get(9)?,
        subtotal: row.get(10)?,
        tax_amount: row.get(11)?,
        shipping_cost: row.get(12)?,
        total_amount: row.get(13)?,
        currency_code: row.get(14)?,
        notes: row.get(15)?,
        internal_notes: row.get(16)?,
        created_at: row.get(17)?,
        updated_at: row.get(18)?,
        created_by: row.get(19)?,
        items: Vec::new(),
    })
}

fn items_of(r: &Reader, order_id: i64) -> Result<Vec<PurchaseOrderItem>> {
    let mut q = r.prepare(
        "SELECT pi.id, pi.purchase_order_id, pi.stock_item_id, pi.supplier_stock_item_id, pi.description,
             pi.supplier_sku, pi.quantity_ordered, pi.quantity_received, pi.unit_cost, pi.line_total,
             pi.currency_code, pi.warehouse_id, pi.notes, pi.created_at, pi.updated_at, si.sku, si.name
         FROM purchase_order_items pi LEFT JOIN stock_items si ON si.id = pi.stock_item_id
         WHERE pi.purchase_order_id = ?1 ORDER BY pi.id",
    )?;
    let rows = q.query_map([order_id], |row| {
        Ok(PurchaseOrderItem {
            id: row.get(0)?,
            purchase_order_id: row.get(1)?,
            stock_item_id: row.get(2)?,
            supplier_stock_item_id: row.get(3)?,
            description: row.get(4)?,
            supplier_sku: row.get(5)?,
            quantity_ordered: row.get(6)?,
            quantity_received: row.get(7)?,
            unit_cost: row.get(8)?,
            line_total: row.get(9)?,
            currency_code: row.get(10)?,
            warehouse_id: row.get(11)?,
            notes: row.get(12)?,
            created_at: row.get(13)?,
            updated_at: row.get(14)?,
            stock_item_sku: row.get(15)?,
            stock_item_name: row.get(16)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find(r: &Reader, id: i64) -> Result<Option<PurchaseOrder>> {
    let found: Option<PurchaseOrder> = r
        .query_row(
            &format!(
                "SELECT {ORDER_COLUMNS} FROM purchase_orders o LEFT JOIN suppliers s ON s.id = o.supplier_id WHERE o.id = ?1"
            ),
            [id],
            read_order,
        )
        .optional()?;
    match found {
        Some(mut order) => {
            order.items = items_of(r, id)?;
            Ok(Some(order))
        }
        None => Ok(None),
    }
}

pub fn get(r: &Reader, id: i64) -> Result<PurchaseOrder> {
    find(r, id)?.ok_or_else(|| Error::not_found("Purchase order not found"))
}

/// All purchase orders that fit, newest first (for the CSV export).
pub fn all(
    r: &Reader,
    status: Option<&str>,
    supplier_id: Option<i64>,
) -> Result<Vec<PurchaseOrder>> {
    let status = status.map(str::trim).filter(|s| !s.is_empty());
    let ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM purchase_orders
             WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR supplier_id = ?2)
             ORDER BY order_date DESC, po_number DESC, id DESC",
        )?;
        let rows = q.query_map(params![status, supplier_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get(r, id)?);
    }
    Ok(out)
}

pub fn page(
    r: &Reader,
    user: &User,
    status: Option<&str>,
    supplier_id: Option<i64>,
    query: &ListQuery,
) -> Result<Page<PurchaseOrder>> {
    const SPEC: ListSpec = ListSpec {
        select: "*",
        from: "purchase_orders o LEFT JOIN suppliers s ON s.id = o.supplier_id",
        sort: &[],
        default_sort: "-order_date",
        ..ListSpec::DEFAULT
    };
    let select = "o.id, o.po_number, o.supplier_id, o.project_id, s.name, s.code, o.status, o.order_date, o.expected_delivery_date, o.received_date, o.subtotal, o.tax_amount, o.shipping_cost, o.total_amount, o.currency_code, o.notes, o.internal_notes, o.created_at, o.updated_at, o.created_by";
    let spec = ListSpec {
        select,
        from: "purchase_orders o LEFT JOIN suppliers s ON s.id = o.supplier_id",
        sort: &[
            ("order_date", "o.order_date"),
            ("po_number", "o.po_number"),
            ("status", "o.status"),
            ("total_amount", "o.total_amount"),
        ],
        default_sort: "-order_date",
        search: &["o.po_number", "s.name", "s.code"],
        ..SPEC
    };
    let mut f = Filter::new();
    if let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) {
        f.bind("o.status = ?", status.to_owned());
    }
    if let Some(id) = supplier_id {
        f.bind("o.supplier_id = ?", id);
    }
    let mut q = query.clone();
    if q.sort.is_none() {
        q.sort = Some("-order_date".to_owned());
    }
    let mapped = twb_core::list(r, user, &spec, &q, f, read_order)?;
    let mut items = Vec::with_capacity(mapped.items.len());
    for mut order in mapped.items {
        order.items = items_of(r, order.id)?;
        items.push(order);
    }
    Ok(Page {
        items,
        total: mapped.total,
        page: mapped.page,
        per_page: mapped.per_page,
    })
}

#[derive(Debug, Clone, Default)]
pub struct NewLine {
    /// The line of the order when an existing line is sent again.
    pub id: Option<i64>,
    pub stock_item_id: Option<i64>,
    pub supplier_stock_item_id: Option<i64>,
    pub description: String,
    pub supplier_sku: Option<String>,
    pub quantity_ordered: Dec4,
    pub unit_cost: Dec4,
    pub warehouse_id: Option<i64>,
    pub notes: Option<String>,
}

pub struct NewOrder {
    pub supplier_id: i64,
    pub project_id: Option<i64>,
    pub order_date: Date,
    pub expected_delivery_date: Option<Date>,
    pub notes: Option<String>,
    pub internal_notes: Option<String>,
    pub currency_code: String,
    pub items: Vec<NewLine>,
}

fn line_total(quantity: Dec4, unit_cost: Dec4, currency: &str) -> Result<Dec4> {
    quantity.mul_round(unit_cost, currency_decimals(currency))
}

fn provisional_number(tx: &Tx) -> Result<String> {
    let next: i64 = tx.query_row(
        "SELECT coalesce(max(id), 0) + 1 FROM purchase_orders",
        [],
        |x| x.get(0),
    )?;
    Ok(format!("PO-TMP-{}-{next}", tx.now().unix()))
}

fn final_number(order_date: Date, id: i64) -> String {
    format!("PO-{}-{id:04}", order_date.format("%Y%m%d"))
}

pub fn create(tx: &Tx, user: &User, new: NewOrder) -> Result<PurchaseOrder> {
    let supplier: Option<i64> = tx
        .query_row(
            "SELECT id FROM suppliers WHERE id = ?1",
            [new.supplier_id],
            |x| x.get(0),
        )
        .optional()?;
    if supplier.is_none() {
        return Err(Error::field(
            "supplier_id",
            "supplier_id does not reference an existing supplier",
        ));
    }
    if let Some(project_id) = new.project_id {
        let found: Option<i64> = tx
            .query_row("SELECT id FROM projects WHERE id = ?1", [project_id], |x| {
                x.get(0)
            })
            .optional()?;
        if found.is_none() {
            return Err(Error::field(
                "project_id",
                "project_id does not reference an existing project",
            ));
        }
    }
    let currency = new.currency_code.trim().to_ascii_uppercase();
    let currency = if currency.is_empty() {
        "EUR".to_owned()
    } else {
        currency
    };
    let now = tx.now();
    let provisional = provisional_number(tx)?;
    tx.execute(
        "INSERT INTO purchase_orders (po_number, supplier_id, project_id, status, order_date,
             expected_delivery_date, subtotal, tax_amount, shipping_cost, total_amount, currency_code, notes,
             internal_notes, created_at, updated_at, created_by)
         VALUES (?1, ?2, ?3, 'draft', ?4, ?5, 0, 0, 0, 0, ?6, ?7, ?8, ?9, ?9, ?10)",
        params![
            provisional,
            new.supplier_id,
            new.project_id,
            new.order_date,
            new.expected_delivery_date,
            currency,
            clean(new.notes.as_deref()),
            clean(new.internal_notes.as_deref()),
            now,
            user.id
        ],
    )?;
    let id = tx.last_insert_rowid();
    let po_number = final_number(new.order_date, id);
    tx.execute(
        "UPDATE purchase_orders SET po_number = ?1 WHERE id = ?2",
        params![po_number, id],
    )?;
    let mut subtotal = Dec4::ZERO;
    for line in &new.items {
        let total = line_total(line.quantity_ordered, line.unit_cost, &currency)?;
        subtotal = subtotal.add(total)?;
        tx.execute(
            "INSERT INTO purchase_order_items (purchase_order_id, stock_item_id, supplier_stock_item_id,
                 description, supplier_sku, quantity_ordered, quantity_received, unit_cost, line_total,
                 currency_code, warehouse_id, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                id,
                line.stock_item_id,
                line.supplier_stock_item_id,
                line.description,
                clean(line.supplier_sku.as_deref()),
                line.quantity_ordered,
                line.unit_cost,
                total,
                currency,
                line.warehouse_id,
                clean(line.notes.as_deref()),
                now
            ],
        )?;
    }
    let total_amount = subtotal;
    tx.execute(
        "UPDATE purchase_orders SET subtotal = ?1, total_amount = ?2 WHERE id = ?3",
        params![subtotal, total_amount, id],
    )?;
    let order = get(tx, id)?;
    tx.log(Change::created("purchase_order", id, &order.po_number).after(&order))?;
    announce(tx, "purchase_order.created", id)?;
    Ok(order)
}

#[derive(Default)]
pub struct OrderEdit {
    pub order_date: Option<Date>,
    /// `Some(None)` clears the date.
    pub expected_delivery_date: Option<Option<Date>>,
    pub notes: Option<Option<String>>,
    pub internal_notes: Option<Option<String>>,
    pub currency_code: Option<String>,
    /// `Some(None)` clears the project.
    pub project_id: Option<Option<i64>>,
    /// Not sent: the items stay.
    pub items: Option<Vec<NewLine>>,
}

pub fn update(tx: &Tx, id: i64, edit: OrderEdit) -> Result<PurchaseOrder> {
    let old = get(tx, id)?;
    if old.status != "draft" {
        return Err(Error::invalid(format!(
            "Cannot update purchase order with status '{}'. Only draft orders can be updated.",
            old.status
        )));
    }
    let project_id = match edit.project_id {
        Some(Some(pid)) => {
            let found: Option<i64> = tx
                .query_row("SELECT id FROM projects WHERE id = ?1", [pid], |x| x.get(0))
                .optional()?;
            if found.is_none() {
                return Err(Error::field(
                    "project_id",
                    "project_id does not reference an existing project",
                ));
            }
            Some(pid)
        }
        Some(None) => None,
        None => old.project_id,
    };
    let order_date = edit.order_date.unwrap_or(old.order_date);
    let expected = match edit.expected_delivery_date {
        Some(value) => value,
        None => old.expected_delivery_date,
    };
    let notes = match edit.notes {
        Some(value) => clean(value.as_deref()),
        None => old.notes.clone(),
    };
    let internal_notes = match edit.internal_notes {
        Some(value) => clean(value.as_deref()),
        None => old.internal_notes.clone(),
    };
    let currency_code = match edit.currency_code {
        Some(code) if !code.trim().is_empty() => code.trim().to_ascii_uppercase(),
        _ => old.currency_code.clone(),
    };
    let currency_code = if currency_code.is_empty() {
        "EUR".to_owned()
    } else {
        currency_code
    };
    let po_number = if order_date == old.order_date {
        old.po_number.clone()
    } else {
        final_number(order_date, id)
    };
    tx.execute(
        "UPDATE purchase_orders SET po_number = ?1, order_date = ?2, expected_delivery_date = ?3,
             project_id = ?4, notes = ?5, internal_notes = ?6, currency_code = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            po_number,
            order_date,
            expected,
            project_id,
            notes,
            internal_notes,
            currency_code,
            tx.now(),
            id
        ],
    )?;
    if let Some(items) = &edit.items {
        tx.execute(
            "DELETE FROM purchase_order_items WHERE purchase_order_id = ?1",
            [id],
        )?;
        let now = tx.now();
        let mut subtotal = Dec4::ZERO;
        for line in items {
            let total = line_total(line.quantity_ordered, line.unit_cost, &currency_code)?;
            subtotal = subtotal.add(total)?;
            tx.execute(
                "INSERT INTO purchase_order_items (purchase_order_id, stock_item_id, supplier_stock_item_id,
                     description, supplier_sku, quantity_ordered, quantity_received, unit_cost, line_total,
                     currency_code, warehouse_id, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![
                    id,
                    line.stock_item_id,
                    line.supplier_stock_item_id,
                    line.description,
                    clean(line.supplier_sku.as_deref()),
                    line.quantity_ordered,
                    line.unit_cost,
                    total,
                    currency_code,
                    line.warehouse_id,
                    clean(line.notes.as_deref()),
                    now
                ],
            )?;
        }
        let tax = old.tax_amount;
        let shipping = old.shipping_cost;
        let total = subtotal.add(tax)?.add(shipping)?;
        tx.execute(
            "UPDATE purchase_orders SET subtotal = ?1, total_amount = ?2 WHERE id = ?3",
            params![subtotal, total, id],
        )?;
    }
    let order = get(tx, id)?;
    tx.log(
        Change::updated("purchase_order", id, &order.po_number)
            .before(&old)
            .after(&order),
    )?;
    announce(tx, "purchase_order.updated", id)?;
    Ok(order)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    if old.status != "draft" {
        return Err(Error::invalid(format!(
            "Cannot delete purchase order with status '{}'. Only draft orders can be deleted.",
            old.status
        )));
    }
    tx.execute(
        "DELETE FROM purchase_order_items WHERE purchase_order_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM purchase_orders WHERE id = ?1", [id])?;
    tx.log(Change::deleted("purchase_order", id, &old.po_number).before(&old))?;
    announce(tx, "purchase_order.deleted", id)?;
    Ok(())
}

pub fn send(tx: &Tx, id: i64) -> Result<PurchaseOrder> {
    let old = get(tx, id)?;
    if old.status != "draft" {
        return Err(Error::invalid(format!(
            "Cannot send purchase order with status '{}'",
            old.status
        )));
    }
    tx.execute(
        "UPDATE purchase_orders SET status = 'sent', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let order = get(tx, id)?;
    tx.log(
        Change::updated("purchase_order", id, &order.po_number)
            .before(&old)
            .after(&order),
    )?;
    announce(tx, "purchase_order.sent", id)?;
    Ok(order)
}

pub fn cancel(tx: &Tx, id: i64) -> Result<PurchaseOrder> {
    let old = get(tx, id)?;
    if old.status == "received" || old.status == "cancelled" {
        return Err(Error::invalid(format!(
            "Cannot cancel purchase order with status '{}'",
            old.status
        )));
    }
    tx.execute(
        "UPDATE purchase_orders SET status = 'cancelled', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let order = get(tx, id)?;
    tx.log(
        Change::updated("purchase_order", id, &order.po_number)
            .before(&old)
            .after(&order),
    )?;
    announce(tx, "purchase_order.cancelled", id)?;
    Ok(order)
}

/// A change of a received quantity from the receive form or the API.
#[derive(Debug, Clone)]
pub struct ReceiveLine {
    pub item_id: i64,
    pub quantity_received: Option<Dec4>,
    pub warehouse_id: Option<i64>,
}

/// Receive an order: set the quantities, mark it received, add the stock movements and post the
/// project cost when it has a project.
pub fn receive(
    tx: &Tx,
    id: i64,
    warehouse_id: Option<i64>,
    lines: &[ReceiveLine],
    received_date: Option<Date>,
    acting_user: Option<i64>,
) -> Result<PurchaseOrder> {
    let old = get(tx, id)?;
    if let Some(warehouse_id) = warehouse_id {
        let active: Option<i64> = tx
            .query_row(
                "SELECT id FROM warehouses WHERE id = ?1 AND is_active = 1",
                [warehouse_id],
                |x| x.get(0),
            )
            .optional()?;
        if active.is_none() {
            return Err(Error::field(
                "warehouse_id",
                "warehouse_id must reference an active warehouse",
            ));
        }
        tx.execute(
            "UPDATE purchase_order_items SET warehouse_id = ?1, updated_at = ?2 WHERE purchase_order_id = ?3",
            params![warehouse_id, tx.now(), id],
        )?;
    }
    for line in lines {
        let belongs: Option<i64> = tx
            .query_row(
                "SELECT id FROM purchase_order_items WHERE id = ?1 AND purchase_order_id = ?2",
                params![line.item_id, id],
                |x| x.get(0),
            )
            .optional()?;
        let Some(item_id) = belongs else {
            continue;
        };
        if let Some(quantity) = line.quantity_received {
            tx.execute(
                "UPDATE purchase_order_items SET quantity_received = ?1, updated_at = ?2 WHERE id = ?3",
                params![quantity, tx.now(), item_id],
            )?;
        }
        if let Some(warehouse_id) = line.warehouse_id {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT id FROM warehouses WHERE id = ?1",
                    [warehouse_id],
                    |x| x.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(Error::field(
                    "warehouse_id",
                    "warehouse_id must reference an active warehouse",
                ));
            }
            tx.execute(
                "UPDATE purchase_order_items SET warehouse_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![warehouse_id, tx.now(), item_id],
            )?;
        }
    }
    let date = received_date.unwrap_or(today(tx)?);
    let order = get(tx, id)?;
    if order.status == "received" || order.status == "cancelled" {
        return Ok(order);
    }
    tx.execute(
        "UPDATE purchase_orders SET status = 'received', received_date = ?1, updated_at = ?2 WHERE id = ?3",
        params![date, tx.now(), id],
    )?;
    create_project_cost(tx, &order, date, acting_user)?;
    for item in &order.items {
        if let (Some(stock_item_id), true) =
            (item.stock_item_id, item.quantity_received > Dec4::ZERO)
        {
            let warehouse_id = match item.warehouse_id {
                Some(id) => Some(id),
                None => tx
                    .query_row(
                        "SELECT id FROM warehouses WHERE is_active = 1 ORDER BY id LIMIT 1",
                        [],
                        |x| x.get(0),
                    )
                    .optional()?,
            };
            if let Some(warehouse_id) = warehouse_id {
                let mut input = MovementInput::new(
                    "purchase",
                    stock_item_id,
                    warehouse_id,
                    item.quantity_received,
                    order.created_by,
                );
                input.reference_type = Some("purchase_order".to_owned());
                input.reference_id = Some(order.id);
                input.unit_cost = Some(item.unit_cost);
                input.reason = Some(format!("Purchase Order {}", order.po_number));
                let (movement_id, _) = record(tx, input)?;
                announce(tx, "stock_movement.created", movement_id)?;
            }
        }
    }
    let updated = get(tx, id)?;
    tx.log(
        Change::updated("purchase_order", id, &updated.po_number)
            .before(&old)
            .after(&updated),
    )?;
    announce(tx, "purchase_order.received", id)?;
    Ok(updated)
}

fn create_project_cost(
    tx: &Tx,
    order: &PurchaseOrder,
    date: Date,
    acting_user: Option<i64>,
) -> Result<()> {
    let (Some(project_id), true) = (order.project_id, order.status != "cancelled") else {
        return Ok(());
    };
    let description = format!("Purchase Order {}", order.po_number);
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM project_costs WHERE project_id = ?1 AND description = ?2 AND cost_date = ?3 LIMIT 1",
            params![project_id, description, date],
            |x| x.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Ok(());
    }
    let decimals = currency_decimals(&order.currency_code);
    let mut received = Dec4::ZERO;
    for item in &order.items {
        if item.quantity_received > Dec4::ZERO {
            let line = item.quantity_received.mul_round(item.unit_cost, decimals)?;
            received = received.add(line)?;
        }
    }
    let mut amount = received.add(order.shipping_cost)?;
    if amount <= Dec4::ZERO {
        amount = order.total_amount;
    }
    if amount <= Dec4::ZERO {
        return Ok(());
    }
    let input = twb_prices::projectcosts::CostInput {
        description: Some(description),
        category_id: None,
        category: Some("material".to_owned()),
        amount: Some(serde_json::Value::String(amount.to_string())),
        cost_date: Some(date.to_string()),
        billable: Some(true),
        notes: Some(format!(
            "Auto-created from purchase order {} (id {})",
            order.po_number, order.id
        )),
        currency_code: Some(order.currency_code.clone()),
    };
    twb_prices::projectcosts::create(
        tx,
        project_id,
        acting_user.unwrap_or(order.created_by),
        &input,
    )?;
    Ok(())
}
