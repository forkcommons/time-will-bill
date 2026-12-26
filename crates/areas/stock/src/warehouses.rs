//! Warehouses (`warehouses`) and the stock of each item in each one (`warehouse_stock`).

use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Change, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User,
};

use crate::items::{self, StockItem};
use crate::util::{announce, clean};

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct Warehouse {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub address: Option<String>,
    pub contact_person: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub created_by: i64,
}

const COLUMNS: &str = "id, name, code, address, contact_person, contact_email, contact_phone, is_active, notes, created_at, updated_at, created_by";

fn read(row: &Row) -> twb_core::rusqlite::Result<Warehouse> {
    Ok(Warehouse {
        id: row.get(0)?,
        name: row.get(1)?,
        code: row.get(2)?,
        address: row.get(3)?,
        contact_person: row.get(4)?,
        contact_email: row.get(5)?,
        contact_phone: row.get(6)?,
        is_active: row.get(7)?,
        notes: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        created_by: row.get(11)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Warehouse>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM warehouses WHERE id = ?1"),
        [id],
        read,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Warehouse> {
    find(r, id)?.ok_or_else(|| Error::not_found("Warehouse not found"))
}

pub fn page(
    r: &Reader,
    user: &User,
    search: Option<&str>,
    active_only: bool,
    query: &ListQuery,
) -> Result<Page<Warehouse>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: "warehouses",
        sort: &[
            ("code", "code"),
            ("name", "name"),
            ("created_at", "created_at"),
        ],
        default_sort: "code",
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    if active_only {
        filter.and("is_active = 1");
    }
    let mut q = query.clone();
    if q.q.is_none() {
        q.q = search.map(str::to_owned);
    }
    let spec = ListSpec {
        search: &["code", "name", "contact_person", "contact_email"],
        ..SPEC
    };
    twb_core::list(r, user, &spec, &q, filter, read)
}

pub struct NewWarehouse {
    pub name: String,
    pub code: String,
    pub address: Option<String>,
    pub contact_person: Option<String>,
    pub contact_email: Option<String>,
    pub contact_phone: Option<String>,
    pub is_active: bool,
    pub notes: Option<String>,
}

pub fn create(tx: &Tx, user: &User, new: NewWarehouse) -> Result<Warehouse> {
    let code = new.code.trim().to_ascii_uppercase();
    if code.is_empty() {
        return Err(Error::field("code", "This field is required."));
    }
    let name = new.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "This field is required."));
    }
    let taken: Option<i64> = tx
        .query_row("SELECT id FROM warehouses WHERE code = ?1", [&code], |x| {
            x.get(0)
        })
        .optional()?;
    if taken.is_some() {
        return Err(Error::invalid(format!(
            "Warehouse with code '{code}' already exists"
        )));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO warehouses (name, code, address, contact_person, contact_email, contact_phone, is_active,
             notes, created_at, updated_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
        params![
            name,
            code,
            clean(new.address.as_deref()),
            clean(new.contact_person.as_deref()),
            clean(new.contact_email.as_deref()),
            clean(new.contact_phone.as_deref()),
            new.is_active,
            clean(new.notes.as_deref()),
            now,
            user.id
        ],
    )?;
    let warehouse = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("warehouse", warehouse.id, &warehouse.name).after(&warehouse))?;
    announce(tx, "warehouse.created", warehouse.id)?;
    Ok(warehouse)
}

#[derive(Default)]
pub struct WarehouseEdit {
    pub code: Option<String>,
    pub name: Option<String>,
    pub address: Option<Option<String>>,
    pub contact_person: Option<Option<String>>,
    pub contact_email: Option<Option<String>>,
    pub contact_phone: Option<Option<String>>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
}

pub fn update(tx: &Tx, id: i64, edit: WarehouseEdit) -> Result<Warehouse> {
    let old = get(tx, id)?;
    let code = match edit.code {
        Some(code) if !code.trim().is_empty() => {
            let code = code.trim().to_ascii_uppercase();
            if code != old.code {
                let taken: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM warehouses WHERE code = ?1 AND id <> ?2",
                        params![code, id],
                        |x| x.get(0),
                    )
                    .optional()?;
                if taken.is_some() {
                    return Err(Error::invalid(format!(
                        "Warehouse with code '{code}' already exists"
                    )));
                }
            }
            code
        }
        _ => old.code.clone(),
    };
    let name = match edit.name {
        Some(name) if !name.trim().is_empty() => name.trim().to_owned(),
        _ => old.name.clone(),
    };
    let text = |value: Option<Option<String>>, old: &Option<String>| match value {
        Some(v) => clean(v.as_deref()),
        None => old.clone(),
    };
    tx.execute(
        "UPDATE warehouses SET code = ?1, name = ?2, address = ?3, contact_person = ?4, contact_email = ?5,
             contact_phone = ?6, is_active = ?7, notes = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            code,
            name,
            text(edit.address, &old.address),
            text(edit.contact_person, &old.contact_person),
            text(edit.contact_email, &old.contact_email),
            text(edit.contact_phone, &old.contact_phone),
            edit.is_active.unwrap_or(old.is_active),
            text(edit.notes, &old.notes),
            tx.now(),
            id
        ],
    )?;
    let warehouse = get(tx, id)?;
    tx.log(
        Change::updated("warehouse", id, &warehouse.name)
            .before(&old)
            .after(&warehouse),
    )?;
    announce(tx, "warehouse.updated", id)?;
    Ok(warehouse)
}

pub fn deactivate(tx: &Tx, id: i64) -> Result<Warehouse> {
    let old = get(tx, id)?;
    tx.execute(
        "UPDATE warehouses SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let warehouse = get(tx, id)?;
    tx.log(
        Change::updated("warehouse", id, &warehouse.name)
            .before(&old)
            .after(&warehouse),
    )?;
    announce(tx, "warehouse.updated", id)?;
    Ok(warehouse)
}

fn has_stock(r: &Reader, id: i64) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM warehouse_stock WHERE warehouse_id = ?1 LIMIT 1",
            [id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub fn hard_delete(tx: &Tx, id: i64) -> Result<()> {
    let warehouse = get(tx, id)?;
    if has_stock(tx, id)? {
        return Err(Error::invalid(
            "Cannot delete warehouse with existing stock. Transfer or remove stock first, or omit hard=true to deactivate.",
        ));
    }
    tx.execute("DELETE FROM warehouses WHERE id = ?1", [id])?;
    tx.log(Change::deleted("warehouse", id, &warehouse.name).before(&warehouse))?;
    announce(tx, "warehouse.deleted", id)?;
    Ok(())
}

/// One row of `warehouse_stock` with the warehouse and the item.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct StockLevel {
    pub warehouse: Warehouse,
    pub stock_item: StockItem,
    pub quantity_on_hand: Dec4,
    pub quantity_reserved: Dec4,
    pub quantity_available: Dec4,
    pub location: Option<String>,
}

fn read_level(row: &Row) -> twb_core::rusqlite::Result<(i64, i64, Dec4, Dec4, Option<String>)> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

fn finish_level(
    r: &Reader,
    warehouse_id: i64,
    stock_item_id: i64,
    on_hand: Dec4,
    reserved: Dec4,
    location: Option<String>,
) -> Result<StockLevel> {
    let warehouse = get(r, warehouse_id)?;
    let stock_item = items::get(r, stock_item_id)?;
    let available = on_hand.sub(reserved)?;
    Ok(StockLevel {
        warehouse,
        stock_item,
        quantity_on_hand: on_hand,
        quantity_reserved: reserved,
        quantity_available: available,
        location,
    })
}

pub fn levels(
    r: &Reader,
    warehouse_id: Option<i64>,
    stock_item_id: Option<i64>,
    category: Option<&str>,
    low_stock_only: bool,
) -> Result<Vec<StockLevel>> {
    let category = category.map(str::trim).filter(|c| !c.is_empty());
    let mut q = r.prepare(
        "SELECT w.warehouse_id, w.stock_item_id, w.quantity_on_hand, w.quantity_reserved, w.location
         FROM warehouse_stock w
         JOIN stock_items i ON i.id = w.stock_item_id
         JOIN warehouses wh ON wh.id = w.warehouse_id
         WHERE (?1 IS NULL OR w.warehouse_id = ?1)
           AND (?2 IS NULL OR w.stock_item_id = ?2)
           AND (?3 IS NULL OR i.category = ?3)
           AND (?4 = 0 OR (i.reorder_point IS NOT NULL AND w.quantity_on_hand < i.reorder_point))
         ORDER BY wh.code, i.name, w.id",
    )?;
    let rows: Vec<(i64, i64, Dec4, Dec4, Option<String>)> = q
        .query_map(
            params![warehouse_id, stock_item_id, category, low_stock_only as i64],
            read_level,
        )?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (wid, sid, on_hand, reserved, location) in rows {
        out.push(finish_level(r, wid, sid, on_hand, reserved, location)?);
    }
    Ok(out)
}

pub fn levels_for_item(r: &Reader, item_id: i64) -> Result<Vec<StockLevel>> {
    levels(r, None, Some(item_id), None, false)
}

/// One row of `warehouse_stock` in a simple shape.
pub fn ensure_row(tx: &Tx, warehouse_id: i64, stock_item_id: i64) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "INSERT OR IGNORE INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved,
             created_at, updated_at)
         VALUES (?1, ?2, 0, 0, ?3, ?3)",
        params![warehouse_id, stock_item_id, now],
    )?;
    Ok(())
}

/// The on-hand and reserved numbers of one item in one warehouse (zeros when there is no row).
pub fn row_numbers(r: &Reader, warehouse_id: i64, stock_item_id: i64) -> Result<(Dec4, Dec4)> {
    Ok(r.query_row(
        "SELECT quantity_on_hand, quantity_reserved FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
        params![warehouse_id, stock_item_id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )
    .optional()?
    .unwrap_or((Dec4::ZERO, Dec4::ZERO)))
}
