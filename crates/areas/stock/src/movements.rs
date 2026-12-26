//! Stock movements (`stock_movements`), valuation layers (`stock_lots`, `stock_lot_allocations`),
//! transfers and adjustments. First in, first out; devaluation keeps a layer at a lower cost.

use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Change, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User,
};

use crate::util::{announce, clean};
use crate::warehouses;

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct Movement {
    pub id: i64,
    pub movement_type: String,
    pub stock_item_id: i64,
    pub warehouse_id: i64,
    pub quantity: Dec4,
    pub reference_type: Option<String>,
    pub reference_id: Option<i64>,
    pub unit_cost: Option<Dec4>,
    pub reason: Option<String>,
    pub notes: Option<String>,
    pub moved_by: i64,
    pub moved_at: Instant,
    pub stock_item_name: Option<String>,
    pub stock_item_sku: Option<String>,
    pub warehouse_code: Option<String>,
    pub warehouse_name: Option<String>,
    pub moved_by_username: Option<String>,
    pub is_devalued: bool,
    pub average_cost: Option<Dec4>,
}

const SELECT: &str = "SELECT m.id, m.movement_type, m.stock_item_id, m.warehouse_id, m.quantity,
    m.reference_type, m.reference_id, m.unit_cost, m.reason, m.notes, m.moved_by, m.moved_at,
    i.name, i.sku, wh.code, wh.name, u.username,
    (m.movement_type = 'devaluation' OR EXISTS (
        SELECT 1 FROM stock_lot_allocations a JOIN stock_lots l ON l.id = a.stock_lot_id
        WHERE a.stock_movement_id = m.id AND l.lot_type = 'devalued')),
    (SELECT CASE WHEN sum(abs(a.quantity)) > 0
        THEN sum(abs(a.quantity) * a.unit_cost) / sum(abs(a.quantity)) END
        FROM stock_lot_allocations a WHERE a.stock_movement_id = m.id)
    FROM stock_movements m
    LEFT JOIN stock_items i ON i.id = m.stock_item_id
    LEFT JOIN warehouses wh ON wh.id = m.warehouse_id
    LEFT JOIN users u ON u.id = m.moved_by";

fn read(row: &Row) -> twb_core::rusqlite::Result<Movement> {
    let average = row.get::<_, Option<i64>>(18)?;
    let average = match average {
        Some(raw) => Some(Dec4::from_raw(raw).round_to(2).map_err(to_sql)?),
        None => None,
    };
    Ok(Movement {
        id: row.get(0)?,
        movement_type: row.get(1)?,
        stock_item_id: row.get(2)?,
        warehouse_id: row.get(3)?,
        quantity: row.get(4)?,
        reference_type: row.get(5)?,
        reference_id: row.get(6)?,
        unit_cost: row.get(7)?,
        reason: row.get(8)?,
        notes: row.get(9)?,
        moved_by: row.get(10)?,
        moved_at: row.get(11)?,
        stock_item_name: row.get(12)?,
        stock_item_sku: row.get(13)?,
        warehouse_code: row.get(14)?,
        warehouse_name: row.get(15)?,
        moved_by_username: row.get(16)?,
        is_devalued: row.get(17)?,
        average_cost: average,
    })
}

fn to_sql(e: Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

pub fn get(r: &Reader, id: i64) -> Result<Movement> {
    r.query_row(&format!("{SELECT} WHERE m.id = ?1"), [id], read)
        .optional()?
        .ok_or_else(|| Error::not_found("Stock movement not found"))
}

pub fn recent_for_item(r: &Reader, item_id: i64, limit: i64) -> Result<Vec<Movement>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE m.stock_item_id = ?1 ORDER BY m.moved_at DESC, m.id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(params![item_id, limit], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Default)]
pub struct MovementFilter {
    pub item_id: Option<i64>,
    pub warehouse_id: Option<i64>,
    pub movement_type: Option<String>,
    pub reference_type: Option<String>,
    pub from: Option<Instant>,
    pub to: Option<Instant>,
}

pub fn page(
    r: &Reader,
    user: &User,
    filter: &MovementFilter,
    query: &ListQuery,
) -> Result<Page<Movement>> {
    const SPEC: ListSpec = ListSpec {
        select: "*",
        from: "stock_movements",
        sort: &[],
        default_sort: "-moved_at",
        ..ListSpec::DEFAULT
    };
    // The joined select is our own text; use a spec with the joins.
    let select = "m.id, m.movement_type, m.stock_item_id, m.warehouse_id, m.quantity, m.reference_type, m.reference_id, m.unit_cost, m.reason, m.notes, m.moved_by, m.moved_at, i.name, i.sku, wh.code, wh.name, u.username, (m.movement_type = 'devaluation' OR EXISTS (SELECT 1 FROM stock_lot_allocations a JOIN stock_lots l ON l.id = a.stock_lot_id WHERE a.stock_movement_id = m.id AND l.lot_type = 'devalued')), (SELECT CASE WHEN sum(abs(a.quantity)) > 0 THEN sum(abs(a.quantity) * a.unit_cost) / sum(abs(a.quantity)) END FROM stock_lot_allocations a WHERE a.stock_movement_id = m.id)";
    let from = "stock_movements m LEFT JOIN stock_items i ON i.id = m.stock_item_id LEFT JOIN warehouses wh ON wh.id = m.warehouse_id LEFT JOIN users u ON u.id = m.moved_by";
    let spec = ListSpec {
        select,
        from,
        sort: &[
            ("moved_at", "m.moved_at"),
            ("quantity", "m.quantity"),
            ("movement_type", "m.movement_type"),
        ],
        cost_sort: &[("unit_cost", "m.unit_cost")],
        default_sort: "-moved_at",
        ..SPEC
    };
    let mut f = Filter::new();
    if let Some(id) = filter.item_id {
        f.bind("m.stock_item_id = ?", id);
    }
    if let Some(id) = filter.warehouse_id {
        f.bind("m.warehouse_id = ?", id);
    }
    if let Some(kind) = filter.movement_type.as_deref().filter(|k| !k.is_empty()) {
        f.bind("m.movement_type = ?", kind.to_owned());
    }
    if let Some(kind) = filter.reference_type.as_deref().filter(|k| !k.is_empty()) {
        f.bind("m.reference_type = ?", kind.to_owned());
    }
    if let Some(from) = filter.from {
        f.bind("m.moved_at >= ?", from.to_string());
    }
    if let Some(to) = filter.to {
        f.bind("m.moved_at <= ?", to.to_string());
    }
    twb_core::list(r, user, &spec, query, f, read)
}

/// All movements that fit, newest first (the movement-history report without paging).
pub fn all(r: &Reader, filter: &MovementFilter) -> Result<Vec<Movement>> {
    let mut clauses = vec!["1=1".to_owned()];
    let mut values: Vec<twb_core::rusqlite::types::Value> = Vec::new();
    if let Some(id) = filter.item_id {
        values.push(id.into());
        clauses.push(format!("m.stock_item_id = ?{}", values.len()));
    }
    if let Some(id) = filter.warehouse_id {
        values.push(id.into());
        clauses.push(format!("m.warehouse_id = ?{}", values.len()));
    }
    if let Some(kind) = filter.movement_type.as_deref().filter(|k| !k.is_empty()) {
        values.push(kind.to_owned().into());
        clauses.push(format!("m.movement_type = ?{}", values.len()));
    }
    if let Some(from) = filter.from {
        values.push(from.to_string().into());
        clauses.push(format!("m.moved_at >= ?{}", values.len()));
    }
    if let Some(to) = filter.to {
        values.push(to.to_string().into());
        clauses.push(format!("m.moved_at <= ?{}", values.len()));
    }
    let sql = format!(
        "{SELECT} WHERE {} ORDER BY m.moved_at DESC, m.id DESC",
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(&values), read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The numbers of one item in one warehouse after a movement.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct WarehouseStockRow {
    pub id: i64,
    pub warehouse_id: i64,
    pub stock_item_id: i64,
    pub quantity_on_hand: Dec4,
    pub quantity_reserved: Dec4,
    pub quantity_available: Dec4,
    pub location: Option<String>,
    pub last_counted_at: Option<Instant>,
    pub last_counted_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

pub fn stock_row(r: &Reader, warehouse_id: i64, stock_item_id: i64) -> Result<WarehouseStockRow> {
    let row = r
        .query_row(
            "SELECT id, warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved, location,
                 last_counted_at, last_counted_by, created_at, updated_at
             FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
            params![warehouse_id, stock_item_id],
            |row| {
                let on_hand: Dec4 = row.get(3)?;
                let reserved: Dec4 = row.get(4)?;
                Ok(WarehouseStockRow {
                    id: row.get(0)?,
                    warehouse_id: row.get(1)?,
                    stock_item_id: row.get(2)?,
                    quantity_on_hand: on_hand,
                    quantity_reserved: reserved,
                    quantity_available: on_hand.sub(reserved).map_err(to_sql)?,
                    location: row.get(5)?,
                    last_counted_at: row.get(6)?,
                    last_counted_by: row.get(7)?,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            },
        )
        .optional()?;
    row.ok_or_else(|| Error::internal("warehouse stock row is missing"))
}

/// The parameters of one movement.
#[derive(Debug, Clone)]
pub struct MovementInput {
    pub movement_type: String,
    pub stock_item_id: i64,
    pub warehouse_id: i64,
    pub quantity: Dec4,
    pub moved_by: i64,
    pub reference_type: Option<String>,
    pub reference_id: Option<i64>,
    pub unit_cost: Option<Dec4>,
    pub reason: Option<String>,
    pub notes: Option<String>,
    pub update_stock: bool,
    pub lot_type: Option<String>,
    pub consume_from_lot_id: Option<i64>,
    pub update_lots: bool,
}

impl MovementInput {
    pub fn new(
        movement_type: impl Into<String>,
        stock_item_id: i64,
        warehouse_id: i64,
        quantity: Dec4,
        moved_by: i64,
    ) -> MovementInput {
        MovementInput {
            movement_type: movement_type.into(),
            stock_item_id,
            warehouse_id,
            quantity,
            moved_by,
            reference_type: None,
            reference_id: None,
            unit_cost: None,
            reason: None,
            notes: None,
            update_stock: true,
            lot_type: None,
            consume_from_lot_id: None,
            update_lots: true,
        }
    }
}

/// Record a movement, update the stock level and the valuation layers. One transaction with its caller.
/// Returns the movement id and the warehouse stock row when the stock was updated.
pub fn record(tx: &Tx, input: MovementInput) -> Result<(i64, Option<WarehouseStockRow>)> {
    let item = crate::items::find(tx, input.stock_item_id)?
        .ok_or_else(|| Error::field("stock_item_id", "Stock item not found"))?;
    let warehouse_exists: Option<i64> = tx
        .query_row(
            "SELECT id FROM warehouses WHERE id = ?1",
            [input.warehouse_id],
            |x| x.get(0),
        )
        .optional()?;
    if warehouse_exists.is_none() {
        return Err(Error::field("warehouse_id", "Warehouse not found"));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO stock_movements (movement_type, stock_item_id, warehouse_id, quantity, reference_type,
             reference_id, unit_cost, reason, notes, moved_by, moved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            input.movement_type,
            input.stock_item_id,
            input.warehouse_id,
            input.quantity,
            input.reference_type,
            input.reference_id,
            input.unit_cost,
            clean(input.reason.as_deref()),
            clean(input.notes.as_deref()),
            input.moved_by,
            now
        ],
    )?;
    let movement_id = tx.last_insert_rowid();

    let mut updated_stock: Option<WarehouseStockRow> = None;
    let mut on_hand_after = Dec4::ZERO;
    if input.update_stock {
        warehouses::ensure_row(tx, input.warehouse_id, input.stock_item_id)?;
        let (on_hand, _reserved) =
            warehouses::row_numbers(tx, input.warehouse_id, input.stock_item_id)?;
        let mut next = on_hand.add(input.quantity)?;
        if next < Dec4::ZERO {
            next = Dec4::ZERO;
        }
        tx.execute(
            "UPDATE warehouse_stock SET quantity_on_hand = ?1, updated_at = ?2
             WHERE warehouse_id = ?3 AND stock_item_id = ?4",
            params![next, now, input.warehouse_id, input.stock_item_id],
        )?;
        on_hand_after = next;
        updated_stock = Some(stock_row(tx, input.warehouse_id, input.stock_item_id)?);
    }

    if input.update_lots && item.is_trackable {
        apply_lot_changes(
            tx,
            &input,
            &item,
            movement_id,
            now,
            on_hand_after,
            updated_stock.is_some(),
        )?;
    }
    Ok((movement_id, updated_stock))
}

#[allow(clippy::too_many_arguments)]
fn apply_lot_changes(
    tx: &Tx,
    input: &MovementInput,
    item: &crate::items::StockItem,
    movement_id: i64,
    now: Instant,
    on_hand_after: Dec4,
    stock_updated: bool,
) -> Result<()> {
    let qty = input.quantity;
    if qty.is_zero() {
        return Ok(());
    }
    let default_cost = item.default_cost.unwrap_or(Dec4::ZERO);
    let make_lot = |lot_type: &str,
                    unit_cost: Dec4,
                    quantity: Dec4,
                    created_at: Instant,
                    notes: Option<&str>|
     -> Result<i64> {
        tx.execute(
            "INSERT INTO stock_lots (stock_item_id, warehouse_id, lot_type, unit_cost, quantity_on_hand,
                 created_at, created_by, source_movement_id, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                input.stock_item_id,
                input.warehouse_id,
                lot_type,
                unit_cost,
                quantity,
                created_at,
                input.moved_by,
                movement_id,
                notes
            ],
        )?;
        Ok(tx.last_insert_rowid())
    };
    let allocate = |lot_id: i64, quantity: Dec4, unit_cost: Dec4| -> Result<()> {
        tx.execute(
            "INSERT INTO stock_lot_allocations (stock_movement_id, stock_lot_id, quantity, unit_cost, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![movement_id, lot_id, quantity, unit_cost, now],
        )?;
        Ok(())
    };

    // Inbound transfer: copy the cost layers of the paired outbound movement.
    if qty > Dec4::ZERO
        && input.movement_type == "transfer"
        && input.reference_type.as_deref() == Some("transfer")
        && input.reference_id.is_some()
    {
        let out_move: Option<i64> = tx
            .query_row(
                "SELECT id FROM stock_movements
                 WHERE movement_type = 'transfer' AND reference_type = 'transfer' AND reference_id = ?1
                   AND stock_item_id = ?2 AND warehouse_id <> ?3 AND quantity < 0
                 ORDER BY id LIMIT 1",
                params![input.reference_id, input.stock_item_id, input.warehouse_id],
                |x| x.get(0),
            )
            .optional()?;
        if let Some(out_id) = out_move {
            let allocations: Vec<(Dec4, Dec4, String, Instant)> = {
                let mut q = tx.prepare(
                    "SELECT a.quantity, a.unit_cost, l.lot_type, l.created_at
                     FROM stock_lot_allocations a JOIN stock_lots l ON l.id = a.stock_lot_id
                     WHERE a.stock_movement_id = ?1 ORDER BY a.id",
                )?;
                let rows = q.query_map([out_id], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?;
                rows.collect::<twb_core::rusqlite::Result<_>>()?
            };
            if !allocations.is_empty() {
                let mut remaining = qty;
                for (alloc_qty, unit_cost, lot_type, created_at) in allocations {
                    if remaining <= Dec4::ZERO {
                        break;
                    }
                    let alloc_qty = crate::util::abs(alloc_qty)?;
                    if alloc_qty <= Dec4::ZERO {
                        continue;
                    }
                    let take = if remaining < alloc_qty {
                        remaining
                    } else {
                        alloc_qty
                    };
                    remaining = remaining.sub(take)?;
                    let dest = make_lot(
                        &lot_type,
                        unit_cost,
                        take,
                        created_at,
                        Some(&format!("Transferred in from movement {out_id}")),
                    )?;
                    allocate(dest, take, unit_cost)?;
                }
                if remaining > Dec4::ZERO {
                    let cost = input.unit_cost.unwrap_or(default_cost);
                    let kind = input.lot_type.as_deref().unwrap_or("normal");
                    let lot = make_lot(kind, cost, remaining, now, None)?;
                    allocate(lot, remaining, cost)?;
                }
                return Ok(());
            }
        }
    }

    if qty > Dec4::ZERO {
        let cost = input.unit_cost.unwrap_or(default_cost);
        let kind = input.lot_type.as_deref().unwrap_or("normal");
        let lot = make_lot(kind, cost, qty, now, None)?;
        allocate(lot, qty, cost)?;
        return Ok(());
    }

    // Rent keeps the value in stock: no layer is consumed.
    if input.movement_type == "rent" {
        return Ok(());
    }

    // Outbound: seed a legacy layer for stock that has no layers yet.
    if stock_updated && !lots_exist(tx, input.stock_item_id, input.warehouse_id)? {
        let pre = on_hand_after.add(crate::util::abs(qty)?)?;
        if pre > Dec4::ZERO {
            tx.execute(
                "INSERT INTO stock_lots (stock_item_id, warehouse_id, lot_type, unit_cost, quantity_on_hand,
                     created_at, created_by, notes)
                 VALUES (?1, ?2, 'normal', ?3, ?4, ?5, ?6, ?7)",
                params![
                    input.stock_item_id,
                    input.warehouse_id,
                    default_cost,
                    pre,
                    now,
                    input.moved_by,
                    "Legacy lot created automatically to support FIFO/valuation layers."
                ],
            )?;
        }
    }

    let remaining_qty = crate::util::abs(qty)?;
    let allow_negative = input.movement_type == "adjustment";

    #[derive(Clone)]
    struct Lot {
        id: i64,
        quantity: Dec4,
        unit_cost: Dec4,
    }
    let mut lots: Vec<Lot> = {
        let mut q = tx.prepare(
            "SELECT id, quantity_on_hand, unit_cost FROM stock_lots
             WHERE stock_item_id = ?1 AND warehouse_id = ?2 AND quantity_on_hand <> 0
             ORDER BY created_at, id",
        )?;
        let rows = q.query_map(params![input.stock_item_id, input.warehouse_id], |row| {
            Ok(Lot {
                id: row.get(0)?,
                quantity: row.get(1)?,
                unit_cost: row.get(2)?,
            })
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    if let Some(preferred_id) = input.consume_from_lot_id {
        let preferred: Option<Lot> = tx
            .query_row(
                "SELECT id, quantity_on_hand, unit_cost FROM stock_lots WHERE id = ?1",
                [preferred_id],
                |row| {
                    Ok(Lot {
                        id: row.get(0)?,
                        quantity: row.get(1)?,
                        unit_cost: row.get(2)?,
                    })
                },
            )
            .optional()?;
        lots.retain(|l| l.id != preferred_id);
        if let Some(pref) = preferred {
            let in_scope: bool = tx.query_row(
                "SELECT stock_item_id = ?1 AND warehouse_id = ?2 FROM stock_lots WHERE id = ?3",
                params![input.stock_item_id, input.warehouse_id, preferred_id],
                |x| x.get(0),
            )?;
            if in_scope && !pref.quantity.is_zero() {
                lots.insert(0, pref);
            }
        }
    }

    let mut remaining = remaining_qty;
    for lot in lots {
        if remaining <= Dec4::ZERO {
            break;
        }
        if lot.quantity.is_zero() {
            continue;
        }
        let available = if lot.quantity > Dec4::ZERO {
            lot.quantity
        } else {
            Dec4::ZERO
        };
        if available <= Dec4::ZERO && !allow_negative {
            continue;
        }
        let take = if allow_negative || remaining < available {
            remaining
        } else {
            available
        };
        if !allow_negative {
            remaining = remaining.sub(take)?;
        }
        let next = lot.quantity.sub(take)?;
        tx.execute(
            "UPDATE stock_lots SET quantity_on_hand = ?1 WHERE id = ?2",
            params![next, lot.id],
        )?;
        allocate(lot.id, take.neg()?, lot.unit_cost)?;
        if allow_negative {
            remaining = Dec4::ZERO;
        }
    }

    if remaining > Dec4::ZERO {
        if allow_negative {
            let fallback = default_cost;
            let lot = make_lot(
                "normal",
                fallback,
                remaining.neg()?,
                now,
                Some("Auto-created lot to support negative adjustment."),
            )?;
            allocate(lot, remaining.neg()?, fallback)?;
        } else {
            return Err(Error::invalid(
                "Insufficient stock lots to cover this movement (lots/FIFO)",
            ));
        }
    }
    Ok(())
}

fn lots_exist(r: &Reader, stock_item_id: i64, warehouse_id: i64) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM stock_lots WHERE stock_item_id = ?1 AND warehouse_id = ?2 LIMIT 1",
            params![stock_item_id, warehouse_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Move a quantity into a new layer at a lower cost without changing the stock level.
/// Returns the devaluation movement id and the new layer id.
#[allow(clippy::too_many_arguments)]
pub fn record_devaluation(
    tx: &Tx,
    stock_item_id: i64,
    warehouse_id: i64,
    quantity: Dec4,
    moved_by: i64,
    new_unit_cost: Dec4,
    reason: Option<String>,
    notes: Option<String>,
) -> Result<(i64, i64)> {
    if quantity <= Dec4::ZERO {
        return Err(Error::invalid("Devaluation quantity must be positive"));
    }
    let item = crate::items::find(tx, stock_item_id)?
        .filter(|i| i.is_trackable)
        .ok_or_else(|| Error::invalid("Item not found or not trackable"))?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO stock_movements (movement_type, stock_item_id, warehouse_id, quantity, unit_cost, reason,
             notes, moved_by, moved_at)
         VALUES ('devaluation', ?1, ?2, 0, ?3, ?4, ?5, ?6, ?7)",
        params![
            stock_item_id,
            warehouse_id,
            new_unit_cost,
            clean(reason.as_deref()),
            clean(notes.as_deref()),
            moved_by,
            now
        ],
    )?;
    let movement_id = tx.last_insert_rowid();
    let default_cost = item.default_cost.unwrap_or(Dec4::ZERO);

    // Seed a legacy layer from the current stock when there are none.
    if !lots_exist(tx, stock_item_id, warehouse_id)? {
        let (on_hand, _) = warehouses::row_numbers(tx, warehouse_id, stock_item_id)?;
        if on_hand > Dec4::ZERO {
            tx.execute(
                "INSERT INTO stock_lots (stock_item_id, warehouse_id, lot_type, unit_cost, quantity_on_hand,
                     created_at, created_by, notes)
                 VALUES (?1, ?2, 'normal', ?3, ?4, ?5, ?6, ?7)",
                params![
                    stock_item_id,
                    warehouse_id,
                    default_cost,
                    on_hand,
                    now,
                    moved_by,
                    "Legacy lot created automatically to support FIFO/valuation layers."
                ],
            )?;
        }
    }

    let lots: Vec<(i64, Dec4, Dec4)> = {
        let mut q = tx.prepare(
            "SELECT id, quantity_on_hand, unit_cost FROM stock_lots
             WHERE stock_item_id = ?1 AND warehouse_id = ?2 AND quantity_on_hand > 0
             ORDER BY created_at, id",
        )?;
        let rows = q.query_map(params![stock_item_id, warehouse_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut remaining = quantity;
    for (lot_id, lot_qty, unit_cost) in lots {
        if remaining <= Dec4::ZERO {
            break;
        }
        if lot_qty <= Dec4::ZERO {
            continue;
        }
        let take = if remaining < lot_qty {
            remaining
        } else {
            lot_qty
        };
        remaining = remaining.sub(take)?;
        tx.execute(
            "UPDATE stock_lots SET quantity_on_hand = quantity_on_hand - ?1 WHERE id = ?2",
            params![take, lot_id],
        )?;
        tx.execute(
            "INSERT INTO stock_lot_allocations (stock_movement_id, stock_lot_id, quantity, unit_cost, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![movement_id, lot_id, take.neg()?, unit_cost, now],
        )?;
    }
    if remaining > Dec4::ZERO {
        return Err(Error::invalid("Insufficient stock to devalue (lots/FIFO)"));
    }
    tx.execute(
        "INSERT INTO stock_lots (stock_item_id, warehouse_id, lot_type, unit_cost, quantity_on_hand,
             created_at, created_by, source_movement_id, notes)
         VALUES (?1, ?2, 'devalued', ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            stock_item_id,
            warehouse_id,
            new_unit_cost,
            quantity,
            now,
            moved_by,
            movement_id,
            "Created by devaluation movement."
        ],
    )?;
    let dest_lot_id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO stock_lot_allocations (stock_movement_id, stock_lot_id, quantity, unit_cost, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![movement_id, dest_lot_id, quantity, new_unit_cost, now],
    )?;
    Ok((movement_id, dest_lot_id))
}

/// Create a transfer: out of one warehouse and into another, with the same reference id.
#[allow(clippy::too_many_arguments)]
pub fn create_transfer(
    tx: &Tx,
    item_id: i64,
    from_warehouse_id: i64,
    to_warehouse_id: i64,
    quantity: Dec4,
    moved_by: i64,
    notes: Option<String>,
    location: Option<String>,
) -> Result<(i64, i64, i64)> {
    if quantity <= Dec4::ZERO {
        return Err(Error::invalid("quantity must be positive"));
    }
    if from_warehouse_id == to_warehouse_id {
        return Err(Error::invalid(
            "Source and destination warehouses must be different",
        ));
    }
    let item =
        crate::items::find(tx, item_id)?.ok_or_else(|| Error::not_found("Stock item not found"))?;
    let from = warehouses::find(tx, from_warehouse_id)?
        .ok_or_else(|| Error::not_found("Warehouse not found"))?;
    let to = warehouses::find(tx, to_warehouse_id)?
        .ok_or_else(|| Error::not_found("Warehouse not found"))?;
    let (on_hand, reserved) = warehouses::row_numbers(tx, from_warehouse_id, item_id)?;
    let available = on_hand.sub(reserved)?;
    if available < quantity {
        return Err(Error::invalid(
            "Insufficient stock available in source warehouse",
        ));
    }
    let max_ref: i64 = tx.query_row(
        "SELECT coalesce(max(reference_id), 0) FROM stock_movements WHERE reference_type = 'transfer'",
        [],
        |x| x.get(0),
    )?;
    let now_ms = tx.now().unix().saturating_mul(1000);
    let reference_id = if now_ms > max_ref {
        now_ms
    } else {
        max_ref + 1
    };
    let reason = format!("Transfer from {} to {}", from.code, to.code);
    let notes = clean(notes.as_deref());

    let mut out = MovementInput::new(
        "transfer",
        item_id,
        from_warehouse_id,
        quantity.neg()?,
        moved_by,
    );
    out.reference_type = Some("transfer".to_owned());
    out.reference_id = Some(reference_id);
    out.reason = Some(reason.clone());
    out.notes = notes.clone();
    let (out_id, _) = record(tx, out)?;

    let mut into = MovementInput::new("transfer", item.id, to_warehouse_id, quantity, moved_by);
    into.reference_type = Some("transfer".to_owned());
    into.reference_id = Some(reference_id);
    into.reason = Some(reason);
    into.notes = notes;
    let (in_id, _) = record(tx, into)?;

    if let Some(location) = clean(location.as_deref()) {
        warehouses::ensure_row(tx, to_warehouse_id, item_id)?;
        tx.execute(
            "UPDATE warehouse_stock SET location = ?1, updated_at = ?2
             WHERE warehouse_id = ?3 AND stock_item_id = ?4",
            params![location, tx.now(), to_warehouse_id, item_id],
        )?;
    }
    tx.log(
        Change::created(
            "stock_transfer",
            reference_id,
            format!("{} {} {} -> {}", quantity, item.sku, from.code, to.code),
        )
        .after(&serde_json::json!({
            "reference_id": reference_id,
            "stock_item_id": item_id,
            "from_warehouse_id": from_warehouse_id,
            "to_warehouse_id": to_warehouse_id,
            "quantity": quantity,
        })),
    )?;
    announce(tx, "stock_transfer.created", reference_id)?;
    Ok((reference_id, out_id, in_id))
}

/// Add an adjustment for the screen (with an optional location).
#[allow(clippy::too_many_arguments)]
pub fn create_adjustment(
    tx: &Tx,
    item_id: i64,
    warehouse_id: i64,
    quantity: Dec4,
    reason: Option<String>,
    notes: Option<String>,
    location: Option<String>,
    moved_by: i64,
) -> Result<Movement> {
    let mut input = MovementInput::new("adjustment", item_id, warehouse_id, quantity, moved_by);
    input.reason = Some(clean(reason.as_deref()).unwrap_or_else(|| "Stock adjustment".to_owned()));
    input.notes = clean(notes.as_deref());
    let (id, _) = record(tx, input)?;
    if let Some(location) = clean(location.as_deref()) {
        warehouses::ensure_row(tx, warehouse_id, item_id)?;
        tx.execute(
            "UPDATE warehouse_stock SET location = ?1, updated_at = ?2
             WHERE warehouse_id = ?3 AND stock_item_id = ?4",
            params![location, tx.now(), warehouse_id, item_id],
        )?;
    }
    let movement = get(tx, id)?;
    tx.log(
        Change::created(
            "stock_movement",
            id,
            format!(
                "{} {} at warehouse {}",
                movement.movement_type, movement.quantity, warehouse_id
            ),
        )
        .after(&movement),
    )?;
    announce(tx, "stock_movement.created", id)?;
    Ok(movement)
}

/// A transfer row as the list and the detail show it.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct TransferRow {
    pub reference_id: i64,
    pub moved_at: Option<Instant>,
    pub stock_item_id: i64,
    pub from_warehouse_id: i64,
    pub to_warehouse_id: i64,
    pub quantity: Dec4,
    pub notes: Option<String>,
    pub movement_ids: Vec<i64>,
    pub stock_item_name: Option<String>,
    pub stock_item_sku: Option<String>,
    pub from_warehouse_code: Option<String>,
    pub from_warehouse_name: Option<String>,
    pub to_warehouse_code: Option<String>,
    pub to_warehouse_name: Option<String>,
    pub moved_by_username: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TransferFilter {
    pub from: Option<Instant>,
    pub to: Option<Instant>,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct Pagination {
    pub page: u32,
    pub per_page: u32,
    pub total: i64,
    pub pages: i64,
    pub has_next: bool,
    pub has_prev: bool,
    pub next_page: Option<u32>,
    pub prev_page: Option<u32>,
}

pub fn pagination(page: u32, per_page: u32, total: i64) -> Pagination {
    let pages = if per_page == 0 {
        1
    } else {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    }
    .max(1);
    let has_next = i64::from(page) < pages;
    let has_prev = page > 1;
    Pagination {
        page,
        per_page,
        total,
        pages,
        has_next,
        has_prev,
        next_page: has_next.then_some(page + 1),
        prev_page: has_prev.then_some(page - 1),
    }
}

fn movement_pair(r: &Reader, reference_id: i64) -> Result<Vec<Movement>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE m.movement_type = 'transfer' AND m.reference_type = 'transfer'
         AND m.reference_id = ?1 ORDER BY m.quantity ASC, m.id ASC"
    ))?;
    let rows = q.query_map([reference_id], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn transfer_from_pair(reference_id: i64, pair: &[Movement]) -> Option<TransferRow> {
    if pair.len() != 2 {
        return None;
    }
    let (out, into) = if pair[0].quantity < Dec4::ZERO {
        (&pair[0], &pair[1])
    } else {
        (&pair[1], &pair[0])
    };
    Some(TransferRow {
        reference_id,
        moved_at: Some(into.moved_at),
        stock_item_id: out.stock_item_id,
        from_warehouse_id: out.warehouse_id,
        to_warehouse_id: into.warehouse_id,
        quantity: crate::util::abs(out.quantity).unwrap_or(Dec4::ZERO),
        notes: out.notes.clone().or_else(|| into.notes.clone()),
        movement_ids: vec![out.id, into.id],
        stock_item_name: out.stock_item_name.clone(),
        stock_item_sku: out.stock_item_sku.clone(),
        from_warehouse_code: out.warehouse_code.clone(),
        from_warehouse_name: out.warehouse_name.clone(),
        to_warehouse_code: into.warehouse_code.clone(),
        to_warehouse_name: into.warehouse_name.clone(),
        moved_by_username: out.moved_by_username.clone(),
    })
}

pub fn transfers(
    r: &Reader,
    filter: &TransferFilter,
    page: u32,
    per_page: u32,
) -> Result<(Vec<TransferRow>, Pagination)> {
    let (where_sql, values): (String, Vec<twb_core::rusqlite::types::Value>) = {
        let mut clauses = vec![
            "m.movement_type = 'transfer'".to_owned(),
            "m.reference_type = 'transfer'".to_owned(),
            "m.reference_id IS NOT NULL".to_owned(),
        ];
        let mut values: Vec<twb_core::rusqlite::types::Value> = Vec::new();
        if let Some(from) = filter.from {
            values.push(from.to_string().into());
            clauses.push(format!("m.moved_at >= ?{}", values.len()));
        }
        if let Some(to) = filter.to {
            values.push(to.to_string().into());
            clauses.push(format!("m.moved_at <= ?{}", values.len()));
        }
        (clauses.join(" AND "), values)
    };
    let total: i64 = r.query_row(
        &format!("SELECT count(DISTINCT m.reference_id) FROM stock_movements m WHERE {where_sql}"),
        twb_core::rusqlite::params_from_iter(&values),
        |x| x.get(0),
    )?;
    let offset = i64::from(page.max(1) - 1) * i64::from(per_page);
    let refs: Vec<i64> = {
        let mut q = r.prepare(&format!(
            "SELECT m.reference_id FROM stock_movements m WHERE {where_sql}
             GROUP BY m.reference_id ORDER BY max(m.moved_at) DESC, m.reference_id DESC
             LIMIT ?{} OFFSET ?{}",
            values.len() + 1,
            values.len() + 2
        ))?;
        let mut all = values.clone();
        all.push(i64::from(per_page).into());
        all.push(offset.into());
        let rows = q.query_map(twb_core::rusqlite::params_from_iter(&all), |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for reference_id in refs {
        let pair = movement_pair(r, reference_id)?;
        if let Some(row) = transfer_from_pair(reference_id, &pair) {
            out.push(row);
        }
    }
    Ok((out, pagination(page.max(1), per_page, total)))
}

pub fn transfer(r: &Reader, reference_id: i64) -> Result<(TransferRow, Vec<Movement>)> {
    let pair = movement_pair(r, reference_id)?;
    match transfer_from_pair(reference_id, &pair) {
        Some(row) => Ok((row, pair)),
        None => Err(Error::not_found("Transfer not found")),
    }
}

/// One page of the transfers list for the screen: items and pagination.
pub fn transfer_reply(
    r: &Reader,
    filter: &TransferFilter,
    page: u32,
    per_page: u32,
) -> Result<serde_json::Value> {
    let (rows, pager) = transfers(r, filter, page, per_page)?;
    Ok(serde_json::json!({
        "transfers": rows,
        "items": rows,
        "total": pager.total,
        "page": pager.page,
        "per_page": pager.per_page,
        "pagination": pager,
    }))
}
