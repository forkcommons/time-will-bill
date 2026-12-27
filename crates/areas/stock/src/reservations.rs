//! Stock reservations (`stock_reservations`) for quotes and invoices, expiry, and the helpers that
//! bills and quotes call to reserve and release stock.

use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Change, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User,
};

use crate::movements::{MovementInput, record};
use crate::util::{announce, clean};
use crate::warehouses;

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct Reservation {
    pub id: i64,
    pub stock_item_id: i64,
    pub warehouse_id: i64,
    pub quantity: Dec4,
    pub reservation_type: String,
    pub reservation_id: i64,
    pub status: String,
    pub expires_at: Option<Instant>,
    pub reserved_by: i64,
    pub reserved_at: Instant,
    pub fulfilled_at: Option<Instant>,
    pub cancelled_at: Option<Instant>,
    pub notes: Option<String>,
    pub is_expired: bool,
    pub stock_item_name: Option<String>,
    pub stock_item_sku: Option<String>,
    pub warehouse_code: Option<String>,
    pub warehouse_name: Option<String>,
}

const SELECT: &str = "SELECT r.id, r.stock_item_id, r.warehouse_id, r.quantity, r.reservation_type,
    r.reservation_id, r.status, r.expires_at, r.reserved_by, r.reserved_at, r.fulfilled_at,
    r.cancelled_at, r.notes,
    (SELECT name FROM stock_items WHERE id = r.stock_item_id),
    (SELECT sku FROM stock_items WHERE id = r.stock_item_id),
    (SELECT code FROM warehouses WHERE id = r.warehouse_id),
    (SELECT name FROM warehouses WHERE id = r.warehouse_id)
    FROM stock_reservations r";

fn read_at(now: Instant) -> impl Fn(&Row) -> twb_core::rusqlite::Result<Reservation> {
    move |row| {
        let status: String = row.get(6)?;
        let expires_at: Option<Instant> = row.get(7)?;
        let is_expired = status == "reserved" && expires_at.is_some_and(|e| now > e);
        Ok(Reservation {
            id: row.get(0)?,
            stock_item_id: row.get(1)?,
            warehouse_id: row.get(2)?,
            quantity: row.get(3)?,
            reservation_type: row.get(4)?,
            reservation_id: row.get(5)?,
            status,
            expires_at,
            reserved_by: row.get(8)?,
            reserved_at: row.get(9)?,
            fulfilled_at: row.get(10)?,
            cancelled_at: row.get(11)?,
            notes: row.get(12)?,
            is_expired,
            stock_item_name: row.get(13)?,
            stock_item_sku: row.get(14)?,
            warehouse_code: row.get(15)?,
            warehouse_name: row.get(16)?,
        })
    }
}

/// Runs work inside its own savepoint; an error rolls the savepoint back so nothing it wrote stays.
fn with_savepoint<T>(tx: &Tx, name: &'static str, work: impl FnOnce() -> Result<T>) -> Result<T> {
    tx.execute_batch(&format!("SAVEPOINT {name}"))?;
    match work() {
        Ok(value) => {
            tx.execute_batch(&format!("RELEASE {name}"))?;
            Ok(value)
        }
        Err(error) => {
            tx.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"))?;
            Err(error)
        }
    }
}

/// Removes the stock allocations of a deleted project (project delete hook; stock owns the table).
pub fn delete_for_project(tx: &Tx, project_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM project_stock_allocations WHERE project_id = ?1",
        [project_id],
    )?;
    Ok(())
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Reservation>> {
    let now = r.now();
    Ok(
        r.query_row(&format!("{SELECT} WHERE r.id = ?1"), [id], read_at(now))
            .optional()?,
    )
}

pub fn get(r: &Reader, id: i64) -> Result<Reservation> {
    find(r, id)?.ok_or_else(|| Error::not_found("Reservation not found"))
}

#[derive(Debug, Clone, Default)]
pub struct ReservationFilter {
    pub status: Option<String>,
    pub reservation_type: Option<String>,
    pub stock_item_id: Option<i64>,
    pub warehouse_id: Option<i64>,
}

pub fn page(
    r: &Reader,
    user: &User,
    filter: &ReservationFilter,
    query: &ListQuery,
) -> Result<Page<Reservation>> {
    let spec = ListSpec {
        select: "*",
        from: "stock_reservations r",
        sort: &[("reserved_at", "r.reserved_at")],
        default_sort: "-reserved_at",
        ..ListSpec::DEFAULT
    };
    let select = "r.id, r.stock_item_id, r.warehouse_id, r.quantity, r.reservation_type, r.reservation_id, r.status, r.expires_at, r.reserved_by, r.reserved_at, r.fulfilled_at, r.cancelled_at, r.notes, (SELECT name FROM stock_items WHERE id = r.stock_item_id), (SELECT sku FROM stock_items WHERE id = r.stock_item_id), (SELECT code FROM warehouses WHERE id = r.warehouse_id), (SELECT name FROM warehouses WHERE id = r.warehouse_id)";
    let spec = ListSpec { select, ..spec };
    let mut f = Filter::new();
    if let Some(status) = filter
        .status
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "all")
    {
        f.bind("r.status = ?", status.to_owned());
    }
    if let Some(kind) = filter.reservation_type.as_deref().filter(|s| !s.is_empty()) {
        f.bind("r.reservation_type = ?", kind.to_owned());
    }
    if let Some(id) = filter.stock_item_id {
        f.bind("r.stock_item_id = ?", id);
    }
    if let Some(id) = filter.warehouse_id {
        f.bind("r.warehouse_id = ?", id);
    }
    let now = r.now();
    twb_core::list(r, user, &spec, query, f, read_at(now))
}

pub fn active_for_item(r: &Reader, item_id: i64) -> Result<Vec<Reservation>> {
    let now = r.now();
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE r.stock_item_id = ?1 AND r.status = 'reserved' ORDER BY r.reserved_at DESC, r.id DESC"
    ))?;
    let rows = q.query_map([item_id], read_at(now))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Release reserved quantity of a warehouse stock row. Refuses to go below zero, as the old model.
fn release_reservation(
    tx: &Tx,
    warehouse_id: i64,
    stock_item_id: i64,
    quantity: Dec4,
) -> Result<()> {
    let (_, reserved) = warehouses::row_numbers(tx, warehouse_id, stock_item_id)?;
    if quantity > reserved {
        return Err(Error::invalid(format!(
            "Cannot release more than reserved. Reserved: {reserved}, Requested: {quantity}"
        )));
    }
    let next = reserved.sub(quantity)?;
    tx.execute(
        "UPDATE warehouse_stock SET quantity_reserved = ?1, updated_at = ?2
         WHERE warehouse_id = ?3 AND stock_item_id = ?4",
        params![next, tx.now(), warehouse_id, stock_item_id],
    )?;
    Ok(())
}

/// Create a reservation and hold the quantity in the warehouse.
#[allow(clippy::too_many_arguments)]
pub fn create(
    tx: &Tx,
    stock_item_id: i64,
    warehouse_id: i64,
    quantity: Dec4,
    reservation_type: &str,
    reservation_id: i64,
    reserved_by: i64,
    expires_in_days: Option<i64>,
    notes: Option<String>,
) -> Result<Reservation> {
    if quantity <= Dec4::ZERO {
        return Err(Error::invalid("Reservation quantity must be positive"));
    }
    with_savepoint(tx, "stock_reservation_create", || {
        warehouses::ensure_row(tx, warehouse_id, stock_item_id)?;
        let (on_hand, reserved) = warehouses::row_numbers(tx, warehouse_id, stock_item_id)?;
        let available = on_hand.sub(reserved)?;
        if quantity > available {
            return Err(Error::invalid(format!(
                "Insufficient stock. Available: {available}, Requested: {quantity}"
            )));
        }
        let now = tx.now();
        let expires_at = expires_in_days
            .filter(|d| *d != 0)
            .map(|days| now.add_seconds(days.saturating_mul(86_400)));
        let next_reserved = reserved.add(quantity)?;
        tx.execute(
            "UPDATE warehouse_stock SET quantity_reserved = ?1, updated_at = ?2
             WHERE warehouse_id = ?3 AND stock_item_id = ?4",
            params![next_reserved, now, warehouse_id, stock_item_id],
        )?;
        tx.execute(
            "INSERT INTO stock_reservations (stock_item_id, warehouse_id, quantity, reservation_type, reservation_id,
                 status, expires_at, reserved_by, reserved_at, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, 'reserved', ?6, ?7, ?8, ?9)",
            params![
                stock_item_id,
                warehouse_id,
                quantity,
                reservation_type,
                reservation_id,
                expires_at,
                reserved_by,
                now,
                clean(notes.as_deref())
            ],
        )?;
        let id = tx.last_insert_rowid();
        let reservation = get(tx, id)?;
        tx.log(
            Change::created(
                "stock_reservation",
                id,
                format!("{reservation_type} #{reservation_id}"),
            )
            .after(&reservation),
        )?;
        announce(tx, "stock_reservation.created", id)?;
        Ok(reservation)
    })
}

pub fn fulfill(tx: &Tx, id: i64) -> Result<Reservation> {
    let old = get(tx, id)?;
    if old.status != "reserved" {
        return Err(Error::invalid(format!(
            "Cannot fulfill reservation with status: {}",
            old.status
        )));
    }
    release_reservation(tx, old.warehouse_id, old.stock_item_id, old.quantity)?;
    let now = tx.now();
    tx.execute(
        "UPDATE stock_reservations SET status = 'fulfilled', fulfilled_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let reservation = get(tx, id)?;
    tx.log(
        Change::updated(
            "stock_reservation",
            id,
            format!("{} #{}", old.reservation_type, old.reservation_id),
        )
        .before(&old)
        .after(&reservation),
    )?;
    announce(tx, "stock_reservation.fulfilled", id)?;
    Ok(reservation)
}

pub fn cancel(tx: &Tx, id: i64) -> Result<Reservation> {
    let old = get(tx, id)?;
    if old.status != "reserved" && old.status != "expired" {
        return Err(Error::invalid(format!(
            "Cannot cancel reservation with status: {}",
            old.status
        )));
    }
    release_reservation(tx, old.warehouse_id, old.stock_item_id, old.quantity)?;
    let now = tx.now();
    tx.execute(
        "UPDATE stock_reservations SET status = 'cancelled', cancelled_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    let reservation = get(tx, id)?;
    tx.log(
        Change::updated(
            "stock_reservation",
            id,
            format!("{} #{}", old.reservation_type, old.reservation_id),
        )
        .before(&old)
        .after(&reservation),
    )?;
    announce(tx, "stock_reservation.cancelled", id)?;
    Ok(reservation)
}

fn expire(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    if old.status != "reserved" {
        return Ok(());
    }
    release_reservation(tx, old.warehouse_id, old.stock_item_id, old.quantity)?;
    tx.execute(
        "UPDATE stock_reservations SET status = 'expired' WHERE id = ?1",
        [id],
    )?;
    tx.log(
        Change::updated(
            "stock_reservation",
            id,
            format!("{} #{}", old.reservation_type, old.reservation_id),
        )
        .before(&old),
    )?;
    announce(tx, "stock_reservation.expired", id)?;
    Ok(())
}

/// Expire all reserved rows that are past `expires_at`. Returns how many were expired.
pub fn expire_overdue(tx: &Tx) -> Result<usize> {
    let now = tx.now();
    let ids: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT id FROM stock_reservations WHERE status = 'reserved' AND expires_at IS NOT NULL
             AND expires_at < ?1 ORDER BY id",
        )?;
        let rows = q.query_map([now], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let count = ids.len();
    for id in ids {
        expire(tx, id)?;
    }
    Ok(count)
}

// ---------------------------------------------------------------------------
// Settings and helpers called by the bills and quotes areas
// ---------------------------------------------------------------------------

pub fn auto_reserve_on_invoice(r: &Reader) -> Result<bool> {
    r.setting("inventory_auto_reserve_on_invoice")
}

pub fn auto_reserve_on_quote_sent(r: &Reader) -> Result<bool> {
    r.setting("inventory_auto_reserve_on_quote_sent")
}

pub fn require_approval_for_adjustments(r: &Reader) -> Result<bool> {
    r.setting("inventory_require_approval_for_adjustments")
}

pub fn user_can_approve_stock_adjustments(user: &User) -> bool {
    user.is_admin || user.can("approve_stock_adjustments")
}

pub fn quote_reservation_expiry_days(r: &Reader) -> Result<i64> {
    r.setting("inventory_quote_reservation_expiry_days")
}

/// What the warehouse of a line has of its stock item (on hand less reserved), or `None` without both.
pub fn stock_left(
    r: &Reader,
    stock_item_id: Option<i64>,
    warehouse_id: Option<i64>,
) -> Result<Option<Dec4>> {
    let (Some(stock_item_id), Some(warehouse_id)) = (stock_item_id, warehouse_id) else {
        return Ok(None);
    };
    let (on_hand, reserved) = warehouses::row_numbers(r, warehouse_id, stock_item_id)?;
    Ok(Some(on_hand.sub(reserved)?))
}

/// Cancel the active reservations of a quote. Returns how many were cancelled.
pub fn cancel_quote_reservations(tx: &Tx, quote_id: i64) -> Result<usize> {
    expire_overdue(tx)?;
    let ids: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT id FROM stock_reservations WHERE reservation_type = 'quote' AND reservation_id = ?1
             AND status = 'reserved' ORDER BY id",
        )?;
        let rows = q.query_map([quote_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let count = ids.len();
    for id in ids {
        cancel(tx, id)?;
    }
    Ok(count)
}

/// Cancel every active reservation of an invoice (a draft cancelled or deleted, or a credit note
/// cancelling the bill). Returns how many were cancelled.
pub fn cancel_invoice_reservations(tx: &Tx, invoice_id: i64) -> Result<usize> {
    expire_overdue(tx)?;
    let ids: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT id FROM stock_reservations WHERE reservation_type = 'invoice' AND reservation_id = ?1
             AND status = 'reserved' ORDER BY id",
        )?;
        let rows = q.query_map([invoice_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let count = ids.len();
    for id in ids {
        cancel(tx, id)?;
    }
    Ok(count)
}

/// Reserve the stock lines of a quote that is sent, when the office turned that on.
pub fn reserve_quote_on_send(tx: &Tx, quote_id: i64, reserved_by: i64) -> Result<Vec<String>> {
    expire_overdue(tx)?;
    if !auto_reserve_on_quote_sent(tx)? {
        return Ok(Vec::new());
    }
    reserve_quote_lines(tx, quote_id, reserved_by, false)
}

/// Reserve the stock lines of a quote that is accepted (only the ones not reserved yet).
pub fn reserve_quote_on_accept(tx: &Tx, quote_id: i64, reserved_by: i64) -> Result<Vec<String>> {
    expire_overdue(tx)?;
    reserve_quote_lines(tx, quote_id, reserved_by, true)
}

fn reserve_quote_lines(
    tx: &Tx,
    quote_id: i64,
    reserved_by: i64,
    skip_existing: bool,
) -> Result<Vec<String>> {
    let days = quote_reservation_expiry_days(tx)?;
    let items: Vec<(i64, String, Dec4, i64, i64)> = {
        let mut q = tx.prepare(
            "SELECT id, description, quantity, stock_item_id, warehouse_id FROM quote_items
             WHERE quote_id = ?1 AND is_stock_item = 1 AND stock_item_id IS NOT NULL AND warehouse_id IS NOT NULL
             ORDER BY id",
        )?;
        let rows = q.query_map([quote_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut warnings = Vec::new();
    for (item_id, description, quantity, stock_item_id, warehouse_id) in items {
        if skip_existing {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM stock_reservations WHERE stock_item_id = ?1 AND warehouse_id = ?2
                     AND reservation_type = 'quote' AND reservation_id = ?3 AND status = 'reserved' LIMIT 1",
                    params![stock_item_id, warehouse_id, quote_id],
                    |x| x.get(0),
                )
                .optional()?;
            if existing.is_some() {
                continue;
            }
        }
        if let Err(e) = create(
            tx,
            stock_item_id,
            warehouse_id,
            quantity,
            "quote",
            quote_id,
            reserved_by,
            Some(days),
            Some(format!("Quote line {item_id}")),
        ) {
            warnings.push(format!(
                "Warning: Could not reserve stock for item {description}: {}",
                e.message
            ));
        }
    }
    Ok(warnings)
}

fn find_invoice_reservation(
    r: &Reader,
    invoice_id: i64,
    stock_item_id: i64,
    warehouse_id: i64,
) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM stock_reservations WHERE stock_item_id = ?1 AND warehouse_id = ?2
         AND reservation_type = 'invoice' AND reservation_id = ?3 AND status = 'reserved' LIMIT 1",
        params![stock_item_id, warehouse_id, invoice_id],
        |x| x.get(0),
    )
    .optional()?)
}

/// Cancel the reserved row of one invoice line, when there is one.
pub fn cancel_invoice_reservation(
    tx: &Tx,
    invoice_id: i64,
    stock_item_id: Option<i64>,
    warehouse_id: Option<i64>,
) -> Result<()> {
    let (Some(stock_item_id), Some(warehouse_id)) = (stock_item_id, warehouse_id) else {
        return Ok(());
    };
    if let Some(id) = find_invoice_reservation(tx, invoice_id, stock_item_id, warehouse_id)? {
        cancel(tx, id)?;
    }
    Ok(())
}

/// Create, change or cancel the reservation of one invoice line when auto-reserve is on.
#[allow(clippy::too_many_arguments)]
pub fn sync_invoice_line_reservation(
    tx: &Tx,
    invoice_id: i64,
    item_id: i64,
    description: &str,
    stock_item_id: Option<i64>,
    warehouse_id: Option<i64>,
    quantity: Dec4,
    previous_stock_item_id: Option<i64>,
    previous_warehouse_id: Option<i64>,
    reserved_by: Option<i64>,
) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    if !auto_reserve_on_invoice(tx)? {
        return Ok(warnings);
    }
    let actor = match reserved_by {
        Some(id) => Some(id),
        None => tx
            .query_row(
                "SELECT created_by FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| x.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten(),
    };
    let Some(actor) = actor else {
        return Ok(warnings);
    };
    // All or nothing: a refused new hold also gives back the old hold and the cancellations.
    tx.execute_batch("SAVEPOINT stock_reserve_line")?;
    let outcome = (|| -> Result<Result<(), Error>> {
        if let (Some(prev_item), Some(prev_wh)) = (previous_stock_item_id, previous_warehouse_id)
            && (Some(prev_item) != stock_item_id || Some(prev_wh) != warehouse_id)
        {
            cancel_invoice_reservation(tx, invoice_id, Some(prev_item), Some(prev_wh))?;
        }
        let (Some(stock_item_id), Some(warehouse_id)) = (stock_item_id, warehouse_id) else {
            cancel_invoice_reservation(
                tx,
                invoice_id,
                previous_stock_item_id,
                previous_warehouse_id,
            )?;
            return Ok(Ok(()));
        };
        if let Some(existing) =
            find_invoice_reservation(tx, invoice_id, stock_item_id, warehouse_id)?
        {
            let existing_row = get(tx, existing)?;
            if existing_row.quantity == quantity {
                return Ok(Ok(()));
            }
            cancel(tx, existing)?;
        }
        if quantity <= Dec4::ZERO {
            return Ok(Ok(()));
        }
        let days = quote_reservation_expiry_days(tx)?;
        match create(
            tx,
            stock_item_id,
            warehouse_id,
            quantity,
            "invoice",
            invoice_id,
            actor,
            Some(days),
            Some(format!("Invoice line {item_id}")),
        ) {
            Ok(_) => Ok(Ok(())),
            Err(e) => Ok(Err(e)),
        }
    })();
    match outcome {
        Ok(Ok(())) => {
            tx.execute_batch("RELEASE stock_reserve_line")?;
        }
        Ok(Err(e)) => {
            tx.execute_batch("ROLLBACK TO stock_reserve_line; RELEASE stock_reserve_line")?;
            warnings.push(format!(
                "Could not reserve stock for line {description}: {}",
                e.message
            ));
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO stock_reserve_line; RELEASE stock_reserve_line")?;
            return Err(e);
        }
    }
    Ok(warnings)
}

/// Ensure reservations exist for all stock lines of an invoice (safe to run twice).
pub fn ensure_invoice_reservations(
    tx: &Tx,
    invoice_id: i64,
    reserved_by: Option<i64>,
) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    if !auto_reserve_on_invoice(tx)? {
        return Ok(warnings);
    }
    let items: Vec<(i64, String, Dec4, i64, i64)> = {
        let mut q = tx.prepare(
            "SELECT id, description, quantity, stock_item_id, warehouse_id FROM invoice_items
             WHERE invoice_id = ?1 AND is_stock_item = 1 AND stock_item_id IS NOT NULL
               AND warehouse_id IS NOT NULL ORDER BY id",
        )?;
        let rows = q.query_map([invoice_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (item_id, description, quantity, stock_item_id, warehouse_id) in items {
        warnings.extend(sync_invoice_line_reservation(
            tx,
            invoice_id,
            item_id,
            &description,
            Some(stock_item_id),
            Some(warehouse_id),
            quantity,
            None,
            None,
            reserved_by,
        )?);
    }
    Ok(warnings)
}

fn invoice_number(r: &Reader, id: i64) -> Result<String> {
    Ok(r.query_row(
        "SELECT invoice_number FROM invoices WHERE id = ?1",
        [id],
        |x| x.get(0),
    )
    .optional()?
    .unwrap_or_else(|| format!("#{id}")))
}

/// Reduce the stock for the stock lines and extra goods of an invoice. Returns warning messages.
pub fn reduce_for_invoice(tx: &Tx, invoice_id: i64, actor_id: Option<i64>) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    let number = invoice_number(tx, invoice_id)?;
    let actor = match actor_id {
        Some(id) => Some(id),
        None => tx
            .query_row(
                "SELECT created_by FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| x.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten(),
    };

    let items: Vec<(i64, String, Dec4, i64, i64, Option<Dec4>)> = {
        let mut q = tx.prepare(
            "SELECT ii.id, ii.description, ii.quantity, ii.stock_item_id, ii.warehouse_id, si.default_cost
             FROM invoice_items ii JOIN stock_items si ON si.id = ii.stock_item_id
             WHERE ii.invoice_id = ?1 AND ii.is_stock_item = 1 AND ii.stock_item_id IS NOT NULL
               AND ii.warehouse_id IS NOT NULL ORDER BY ii.id",
        )?;
        let rows = q.query_map([invoice_id], |x| {
            Ok((
                x.get(0)?,
                x.get(1)?,
                x.get(2)?,
                x.get(3)?,
                x.get(4)?,
                x.get(5)?,
            ))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (item_id, description, quantity, stock_item_id, warehouse_id, unit_cost) in items {
        let marker = format!("invoice_line:{item_id}");
        // Stock is taken once: a bill sent and then paid must not take it twice.
        let already: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM stock_movements WHERE movement_type = 'sale'
               AND reference_type = 'invoice' AND reference_id = ?1 AND notes = ?2)",
            params![invoice_id, marker],
            |x| x.get(0),
        )?;
        if already {
            continue;
        }
        let Some(actor) = actor else {
            warnings.push(format!(
                "Could not reduce stock for item {description}: no person to record the movement"
            ));
            continue;
        };
        let result = with_savepoint(tx, "stock_reduce_line", || {
            if let Some(id) = find_invoice_reservation(tx, invoice_id, stock_item_id, warehouse_id)?
            {
                fulfill(tx, id)?;
            }
            let mut input =
                MovementInput::new("sale", stock_item_id, warehouse_id, quantity.neg()?, actor);
            input.reference_type = Some("invoice".to_owned());
            input.reference_id = Some(invoice_id);
            input.unit_cost = unit_cost;
            input.notes = Some(marker.clone());
            input.reason = Some(format!("Invoice {number}"));
            record(tx, input)?;
            Ok(())
        });
        if let Err(e) = result {
            warnings.push(format!(
                "Could not reduce stock for item {description}: {}",
                e.message
            ));
        }
    }

    let goods: Vec<(i64, String, Dec4, i64, Option<Dec4>)> = {
        let mut q = tx.prepare(
            "SELECT g.id, g.name, g.quantity, g.stock_item_id, si.default_cost
             FROM extra_goods g JOIN stock_items si ON si.id = g.stock_item_id
             WHERE g.invoice_id = ?1 AND g.stock_item_id IS NOT NULL ORDER BY g.id",
        )?;
        let rows = q.query_map([invoice_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (id, name, quantity, stock_item_id, unit_cost) in goods {
        let marker = format!("invoice_extra_good:{id}");
        let already: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM stock_movements WHERE movement_type = 'sale'
               AND reference_type = 'invoice_extra_good' AND reference_id = ?1 AND notes = ?2)",
            params![invoice_id, marker],
            |x| x.get(0),
        )?;
        if already {
            continue;
        }
        let Some(actor) = actor else {
            warnings.push(format!(
                "Could not reduce stock for extra good {name}: no person to record the movement"
            ));
            continue;
        };
        let result = with_savepoint(tx, "stock_reduce_good", || {
            let first: Option<i64> = tx
                .query_row(
                    "SELECT ws.warehouse_id FROM warehouse_stock ws JOIN warehouses w ON w.id = ws.warehouse_id
                     WHERE ws.stock_item_id = ?1 AND w.is_active = 1
                     ORDER BY ws.quantity_on_hand DESC, ws.id LIMIT 1",
                    [stock_item_id],
                    |x| x.get(0),
                )
                .optional()?;
            let warehouse_id: Option<i64> = match first {
                Some(id) => Some(id),
                None => tx
                    .query_row(
                        "SELECT id FROM warehouses WHERE is_active = 1 ORDER BY id LIMIT 1",
                        [],
                        |x| x.get(0),
                    )
                    .optional()?,
            };
            let Some(warehouse_id) = warehouse_id else {
                return Ok(());
            };
            let mut input =
                MovementInput::new("sale", stock_item_id, warehouse_id, quantity.neg()?, actor);
            input.reference_type = Some("invoice_extra_good".to_owned());
            input.reference_id = Some(invoice_id);
            input.unit_cost = unit_cost;
            input.notes = Some(marker.clone());
            input.reason = Some(format!("Invoice {number} extra good: {name}"));
            record(tx, input)?;
            Ok(())
        });
        if let Err(e) = result {
            warnings.push(format!(
                "Could not reduce stock for extra good {name}: {}",
                e.message
            ));
        }
    }
    Ok(warnings)
}
