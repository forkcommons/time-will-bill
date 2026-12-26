//! Stock items (`stock_items`), their supplier links and their stock across warehouses.

use std::collections::BTreeMap;

use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx,
    User, currency_decimals,
};

use crate::movements::Movement;
use crate::reservations::Reservation;
use crate::suppliers::{self, LinkInput, SupplierStockItem};
use crate::util::{announce, clean};
use crate::warehouses::{self, StockLevel};

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct StockItem {
    pub id: i64,
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub unit: String,
    pub default_cost: Option<Dec4>,
    pub default_price: Option<Dec4>,
    pub currency_code: String,
    pub barcode: Option<String>,
    pub is_active: bool,
    pub is_trackable: bool,
    pub reorder_point: Option<Dec4>,
    pub reorder_quantity: Option<Dec4>,
    pub supplier: Option<String>,
    pub supplier_sku: Option<String>,
    pub image_url: Option<String>,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub created_by: i64,
    pub total_quantity_on_hand: Option<Dec4>,
    pub total_quantity_reserved: Option<Dec4>,
    pub total_quantity_available: Option<Dec4>,
    pub is_low_stock: bool,
}

/// The columns of a stock item, with its totals across all warehouses.
pub const ITEM_SELECT: &str = "i.id, i.sku, i.name, i.description, i.category, i.unit, i.default_cost,
    i.default_price, i.currency_code, i.barcode, i.is_active, i.is_trackable, i.reorder_point,
    i.reorder_quantity, i.supplier, i.supplier_sku, i.image_url, i.notes, i.created_at, i.updated_at,
    i.created_by,
    (SELECT coalesce(sum(w.quantity_on_hand), 0) FROM warehouse_stock w WHERE w.stock_item_id = i.id),
    (SELECT coalesce(sum(w.quantity_reserved), 0) FROM warehouse_stock w WHERE w.stock_item_id = i.id),
    (SELECT 1 FROM warehouse_stock w WHERE w.stock_item_id = i.id AND i.reorder_point IS NOT NULL
        AND w.quantity_on_hand < i.reorder_point LIMIT 1)";

pub(crate) fn read(row: &Row) -> twb_core::rusqlite::Result<StockItem> {
    let is_trackable: bool = row.get(11)?;
    let reorder_point: Option<Dec4> = row.get(12)?;
    let on_hand: Dec4 = row.get(21)?;
    let reserved: Dec4 = row.get(22)?;
    let low: Option<i64> = row.get(23)?;
    let available = on_hand
        .sub(reserved)
        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    Ok(StockItem {
        id: row.get(0)?,
        sku: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        category: row.get(4)?,
        unit: row.get(5)?,
        default_cost: row.get(6)?,
        default_price: row.get(7)?,
        currency_code: row.get(8)?,
        barcode: row.get(9)?,
        is_active: row.get(10)?,
        is_trackable,
        reorder_point,
        reorder_quantity: row.get(13)?,
        supplier: row.get(14)?,
        supplier_sku: row.get(15)?,
        image_url: row.get(16)?,
        notes: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        created_by: row.get(20)?,
        total_quantity_on_hand: is_trackable.then_some(on_hand),
        total_quantity_reserved: is_trackable.then_some(reserved),
        total_quantity_available: is_trackable.then_some(available),
        is_low_stock: is_trackable && reorder_point.is_some() && low.is_some(),
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<StockItem>> {
    Ok(r.query_row(
        &format!("SELECT {ITEM_SELECT} FROM stock_items i WHERE i.id = ?1"),
        [id],
        read,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<StockItem> {
    find(r, id)?.ok_or_else(|| Error::not_found("Stock item not found"))
}

fn active_item(r: &Reader, id: i64) -> Result<StockItem> {
    find(r, id)?.ok_or_else(|| Error::not_found("Item not found or inactive"))
}

/// One page of stock items. Newest names first? As the old program: by name.
pub fn page(
    r: &Reader,
    user: &User,
    search: Option<&str>,
    category: Option<&str>,
    active_only: bool,
    low_stock_only: bool,
    query: &ListQuery,
) -> Result<Page<StockItem>> {
    const SPEC: ListSpec = ListSpec {
        select: ITEM_SELECT,
        from: "stock_items i",
        sort: &[
            ("name", "i.name"),
            ("sku", "i.sku"),
            ("category", "i.category"),
            ("created_at", "i.created_at"),
            ("updated_at", "i.updated_at"),
        ],
        price_sort: &[("default_price", "i.default_price")],
        cost_sort: &[("default_cost", "i.default_cost")],
        default_sort: "name",
        search: &["i.sku", "i.name", "i.barcode", "i.description"],
    };
    let mut filter = Filter::new();
    if active_only {
        filter.and("i.is_active = 1");
    }
    if let Some(category) = category.map(str::trim).filter(|c| !c.is_empty()) {
        filter.bind("i.category = ?", category.to_owned());
    }
    if low_stock_only {
        filter.and(
            "i.is_trackable = 1 AND i.reorder_point IS NOT NULL AND EXISTS (
                SELECT 1 FROM warehouse_stock w WHERE w.stock_item_id = i.id AND w.quantity_on_hand < i.reorder_point)",
        );
    }
    let mut q = query.clone();
    if q.q.is_none() {
        q.q = search.map(str::to_owned);
    }
    twb_core::list(r, user, &SPEC, &q, filter, read)
}

#[derive(Debug, Default)]
pub struct NewItem {
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub unit: String,
    pub default_cost: Option<Dec4>,
    pub default_price: Option<Dec4>,
    pub currency_code: String,
    pub barcode: Option<String>,
    pub is_active: bool,
    pub is_trackable: bool,
    pub reorder_point: Option<Dec4>,
    pub reorder_quantity: Option<Dec4>,
    pub supplier: Option<String>,
    pub supplier_sku: Option<String>,
    pub image_url: Option<String>,
    pub notes: Option<String>,
    pub links: Vec<LinkInput>,
}

/// Zero or nothing: `None`, as the old program stored it.
fn optional_money(value: Option<Dec4>) -> Option<Dec4> {
    value.filter(|v| !v.is_zero())
}

fn check_code(r: &Reader, value: &str) -> Result<String> {
    if value.trim().is_empty() {
        return crate::util::office_currency(r);
    }
    let code = value.trim().to_ascii_uppercase();
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(code)
    } else {
        Err(Error::field(
            "currency_code",
            "A currency has three letters, like EUR.",
        ))
    }
}

fn sku_taken(r: &Reader, sku: &str, except: Option<i64>) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM stock_items WHERE sku = ?1 AND id IS NOT ?2",
            params![sku, except],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

pub fn create(tx: &Tx, user: &User, new: NewItem) -> Result<StockItem> {
    let sku = new.sku.trim().to_ascii_uppercase();
    if sku.is_empty() {
        return Err(Error::field("sku", "This field is required."));
    }
    let name = new.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "This field is required."));
    }
    if sku_taken(tx, &sku, None)? {
        return Err(Error::field(
            "sku",
            "SKU already exists. Please use a different SKU.",
        ));
    }
    let unit = match clean(Some(&new.unit)) {
        Some(u) => u,
        None => "pcs".to_owned(),
    };
    let currency_code = check_code(tx, &new.currency_code)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO stock_items (sku, name, description, category, unit, default_cost, default_price,
             currency_code, barcode, is_active, is_trackable, reorder_point, reorder_quantity, supplier,
             supplier_sku, image_url, notes, created_at, updated_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18, ?19)",
        params![
            sku,
            name,
            clean(new.description.as_deref()),
            clean(new.category.as_deref()),
            unit,
            optional_money(new.default_cost),
            optional_money(new.default_price),
            currency_code,
            clean(new.barcode.as_deref()),
            new.is_active,
            new.is_trackable,
            optional_money(new.reorder_point),
            optional_money(new.reorder_quantity),
            clean(new.supplier.as_deref()),
            clean(new.supplier_sku.as_deref()),
            clean(new.image_url.as_deref()),
            clean(new.notes.as_deref()),
            now,
            user.id
        ],
    )?;
    let id = tx.last_insert_rowid();
    if !new.links.is_empty() {
        suppliers::save_item_links(tx, id, &currency_code, &new.links)?;
    }
    let item = get(tx, id)?;
    tx.log(Change::created("stock_item", id, &item.name).after(&item))?;
    announce(tx, "stock_item.created", id)?;
    Ok(item)
}

#[derive(Default)]
pub struct ItemEdit {
    pub sku: Option<String>,
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub category: Option<Option<String>>,
    pub unit: Option<String>,
    pub default_cost: Option<Option<Dec4>>,
    pub default_price: Option<Option<Dec4>>,
    pub currency_code: Option<String>,
    pub barcode: Option<Option<String>>,
    pub is_active: Option<bool>,
    pub is_trackable: Option<bool>,
    pub reorder_point: Option<Option<Dec4>>,
    pub reorder_quantity: Option<Option<Dec4>>,
    pub supplier: Option<Option<String>>,
    pub supplier_sku: Option<Option<String>>,
    pub image_url: Option<Option<String>>,
    pub notes: Option<Option<String>>,
    /// Not sent: links stay as they are.
    pub links: Option<Vec<LinkInput>>,
}

pub fn update(tx: &Tx, id: i64, edit: ItemEdit) -> Result<StockItem> {
    let old = get(tx, id)?;
    let sku = match edit.sku {
        Some(sku) => {
            let sku = sku.trim().to_ascii_uppercase();
            if sku.is_empty() {
                return Err(Error::field("sku", "This field is required."));
            }
            if sku != old.sku && sku_taken(tx, &sku, Some(id))? {
                return Err(Error::field(
                    "sku",
                    "SKU already exists. Please use a different SKU.",
                ));
            }
            sku
        }
        None => old.sku.clone(),
    };
    let name = match edit.name {
        Some(name) => {
            let name = name.trim().to_owned();
            if name.is_empty() {
                return Err(Error::field("name", "This field is required."));
            }
            name
        }
        None => old.name.clone(),
    };
    let unit = match edit.unit {
        Some(u) => clean(Some(&u)).unwrap_or_else(|| "pcs".to_owned()),
        None => old.unit.clone(),
    };
    let currency_code = match edit.currency_code {
        Some(code) => check_code(tx, &code)?,
        None => old.currency_code.clone(),
    };
    let money = |value: Option<Option<Dec4>>, old: Option<Dec4>| match value {
        Some(v) => optional_money(v),
        None => old,
    };
    let text = |value: Option<Option<String>>, old: &Option<String>| match value {
        Some(v) => clean(v.as_deref()),
        None => old.clone(),
    };
    tx.execute(
        "UPDATE stock_items SET sku = ?1, name = ?2, description = ?3, category = ?4, unit = ?5,
             default_cost = ?6, default_price = ?7, currency_code = ?8, barcode = ?9, is_active = ?10,
             is_trackable = ?11, reorder_point = ?12, reorder_quantity = ?13, supplier = ?14, supplier_sku = ?15,
             image_url = ?16, notes = ?17, updated_at = ?18 WHERE id = ?19",
        params![
            sku,
            name,
            text(edit.description, &old.description),
            text(edit.category, &old.category),
            unit,
            money(edit.default_cost, old.default_cost),
            money(edit.default_price, old.default_price),
            currency_code,
            text(edit.barcode, &old.barcode),
            edit.is_active.unwrap_or(old.is_active),
            edit.is_trackable.unwrap_or(old.is_trackable),
            money(edit.reorder_point, old.reorder_point),
            money(edit.reorder_quantity, old.reorder_quantity),
            text(edit.supplier, &old.supplier),
            text(edit.supplier_sku, &old.supplier_sku),
            text(edit.image_url, &old.image_url),
            text(edit.notes, &old.notes),
            tx.now(),
            id
        ],
    )?;
    if let Some(links) = &edit.links {
        suppliers::save_item_links(tx, id, &currency_code, links)?;
    }
    let item = get(tx, id)?;
    tx.log(
        Change::updated("stock_item", id, &item.name)
            .before(&old)
            .after(&item),
    )?;
    announce(tx, "stock_item.updated", id)?;
    Ok(item)
}

pub fn deactivate(tx: &Tx, id: i64) -> Result<StockItem> {
    let old = get(tx, id)?;
    tx.execute(
        "UPDATE stock_items SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let item = get(tx, id)?;
    tx.log(
        Change::updated("stock_item", id, &item.name)
            .before(&old)
            .after(&item),
    )?;
    announce(tx, "stock_item.updated", id)?;
    Ok(item)
}

/// Delete a stock item that has no stock and no movement history.
pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let item = get(tx, id)?;
    let stock: Option<i64> = tx
        .query_row(
            "SELECT id FROM warehouse_stock WHERE stock_item_id = ?1 LIMIT 1",
            [id],
            |x| x.get(0),
        )
        .optional()?;
    let movement: Option<i64> = tx
        .query_row(
            "SELECT id FROM stock_movements WHERE stock_item_id = ?1 LIMIT 1",
            [id],
            |x| x.get(0),
        )
        .optional()?;
    if stock.is_some() || movement.is_some() {
        return Err(Error::conflict(
            "Cannot delete stock item with existing stock or movement history.",
        ));
    }
    tx.execute(
        "DELETE FROM supplier_stock_items WHERE stock_item_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM stock_items WHERE id = ?1", [id])?;
    tx.log(Change::deleted("stock_item", id, &item.name).before(&item))?;
    announce(tx, "stock_item.deleted", id)?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct AvailabilityRow {
    pub warehouse_id: i64,
    pub warehouse_code: String,
    pub warehouse_name: String,
    pub quantity_on_hand: Option<Dec4>,
    pub quantity_reserved: Option<Dec4>,
    pub quantity_available: Dec4,
    pub location: Option<String>,
}

pub fn availability(
    r: &Reader,
    item_id: i64,
    warehouse_id: Option<i64>,
) -> Result<Vec<AvailabilityRow>> {
    let mut q = r.prepare(
        "SELECT w.warehouse_id, wh.code, wh.name, w.quantity_on_hand, w.quantity_reserved, w.location
         FROM warehouse_stock w JOIN warehouses wh ON wh.id = w.warehouse_id
         WHERE w.stock_item_id = ?1 AND (?2 IS NULL OR w.warehouse_id = ?2)
         ORDER BY wh.code, w.id",
    )?;
    let rows = q.query_map(params![item_id, warehouse_id], |row| {
        let on_hand: Dec4 = row.get(3)?;
        let reserved: Dec4 = row.get(4)?;
        Ok(AvailabilityRow {
            warehouse_id: row.get(0)?,
            warehouse_code: row.get(1)?,
            warehouse_name: row.get(2)?,
            quantity_on_hand: Some(on_hand),
            quantity_reserved: Some(reserved),
            quantity_available: on_hand
                .sub(reserved)
                .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
            location: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct ItemSearchRow {
    pub id: i64,
    pub sku: String,
    pub name: String,
    pub default_price: Option<Dec4>,
    pub default_cost: Option<Dec4>,
    pub unit: String,
    pub description: Option<String>,
    pub is_trackable: bool,
    pub currency_code: String,
}

/// Up to 50 items for a drop-down list.
pub fn search(r: &Reader, search: Option<&str>, active_only: bool) -> Result<Vec<ItemSearchRow>> {
    let like = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.replace('%', "\\%").replace('_', "\\_")));
    let mut q = r.prepare(
        "SELECT id, sku, name, default_price, default_cost, unit, description, is_trackable, currency_code
         FROM stock_items
         WHERE (?1 = 0 OR is_active = 1)
           AND (?2 IS NULL OR twb_lower(sku) LIKE twb_lower(?2) ESCAPE '\\'
                OR twb_lower(name) LIKE twb_lower(?2) ESCAPE '\\'
                OR twb_lower(coalesce(barcode, '')) LIKE twb_lower(?2) ESCAPE '\\')
         ORDER BY name, id LIMIT 50",
    )?;
    let rows = q.query_map(params![active_only as i64, like], |row| {
        Ok(ItemSearchRow {
            id: row.get(0)?,
            sku: row.get(1)?,
            name: row.get(2)?,
            default_price: row.get(3)?,
            default_cost: row.get(4)?,
            unit: row.get(5)?,
            description: row.get(6)?,
            is_trackable: row.get(7)?,
            currency_code: row.get(8)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// All active items in the short shape the forms use.
pub fn all_for_choices(r: &Reader) -> Result<Vec<ItemSearchRow>> {
    let mut q = r.prepare(
        "SELECT id, sku, name, default_price, default_cost, unit, description, is_trackable, currency_code
         FROM stock_items WHERE is_active = 1 ORDER BY name, id",
    )?;
    let rows = q.query_map([], |row| {
        Ok(ItemSearchRow {
            id: row.get(0)?,
            sku: row.get(1)?,
            name: row.get(2)?,
            default_price: row.get(3)?,
            default_cost: row.get(4)?,
            unit: row.get(5)?,
            description: row.get(6)?,
            is_trackable: row.get(7)?,
            currency_code: row.get(8)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One line of a warehouse's valuation breakdown: lots of the same cost, type and day.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct LotRow {
    pub quantity: Dec4,
    pub unit_cost: Dec4,
    pub lot_type: String,
    pub devaluation_percentage: Option<Dec4>,
    pub is_devalued: bool,
    pub created_at: Instant,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct LotGroup {
    pub warehouse_id: i64,
    pub warehouse_code: String,
    pub warehouse_name: String,
    pub lots: Vec<LotRow>,
    pub total_quantity: Dec4,
    pub total_value: Dec4,
}

/// The remaining lots of an item, grouped by warehouse, as the detail page shows them.
pub fn lots_of_item(r: &Reader, item: &StockItem) -> Result<Vec<LotGroup>> {
    if !item.is_trackable {
        return Ok(Vec::new());
    }
    #[derive(Clone)]
    struct LotSource {
        warehouse_id: i64,
        warehouse_code: String,
        warehouse_name: String,
        unit_cost: Dec4,
        lot_type: String,
        created_at: Instant,
        quantity: Dec4,
    }
    type GroupKey = (i64, String, String);
    type WarehouseLots = (String, String, BTreeMap<GroupKey, (LotSource, Dec4)>);
    let mut q = r.prepare(
        "SELECT l.warehouse_id, wh.code, wh.name, l.unit_cost, l.lot_type, l.created_at, l.quantity_on_hand
         FROM stock_lots l JOIN warehouses wh ON wh.id = l.warehouse_id
         WHERE l.stock_item_id = ?1 AND l.quantity_on_hand > 0
         ORDER BY l.warehouse_id, l.created_at, l.id",
    )?;
    let rows: Vec<LotSource> = q
        .query_map([item.id], |row| {
            Ok(LotSource {
                warehouse_id: row.get(0)?,
                warehouse_code: row.get(1)?,
                warehouse_name: row.get(2)?,
                unit_cost: row.get(3)?,
                lot_type: row.get(4)?,
                created_at: row.get(5)?,
                quantity: row.get(6)?,
            })
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let decimals = currency_decimals(&item.currency_code);
    // warehouse_id -> (warehouse, key -> (lot, quantity))
    let mut groups: BTreeMap<i64, WarehouseLots> = BTreeMap::new();
    for row in rows {
        let day: String = row.created_at.to_string().chars().take(10).collect();
        let key = (row.unit_cost.raw(), row.lot_type.clone(), day);
        let entry = groups.entry(row.warehouse_id).or_insert_with(|| {
            (
                row.warehouse_code.clone(),
                row.warehouse_name.clone(),
                BTreeMap::new(),
            )
        });
        match entry.2.get_mut(&key) {
            Some((_, quantity)) => {
                *quantity = quantity.add(row.quantity).map_err(to_sql_err)?;
            }
            None => {
                entry.2.insert(key, (row.clone(), row.quantity));
            }
        }
    }
    let mut out = Vec::new();
    for (warehouse_id, (warehouse_code, warehouse_name, map)) in groups {
        let mut lots = Vec::new();
        let mut total_quantity = Dec4::ZERO;
        let mut total_value = Dec4::ZERO;
        for (_, (row, quantity)) in map {
            let percentage = match item.default_cost.filter(|c| *c > Dec4::ZERO) {
                Some(base) => {
                    let diff = base.sub(row.unit_cost).map_err(to_sql_err)?;
                    Some(diff.percent_of(base, 2).map_err(to_sql_err)?)
                }
                None => None,
            };
            let is_devalued =
                row.lot_type == "devalued" || percentage.is_some_and(|p| p > Dec4::ZERO);
            let value = quantity
                .mul_round(row.unit_cost, decimals)
                .map_err(to_sql_err)?;
            total_quantity = total_quantity.add(quantity).map_err(to_sql_err)?;
            total_value = total_value.add(value).map_err(to_sql_err)?;
            lots.push(LotRow {
                quantity,
                unit_cost: row.unit_cost,
                lot_type: row.lot_type.clone(),
                devaluation_percentage: percentage,
                is_devalued,
                created_at: row.created_at,
            });
        }
        out.push(LotGroup {
            warehouse_id,
            warehouse_code,
            warehouse_name,
            lots,
            total_quantity,
            total_value,
        });
    }
    Ok(out)
}

fn to_sql_err(e: Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

/// An item with everything its detail page shows.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct ItemDetail {
    pub item: StockItem,
    pub suppliers: Vec<SupplierStockItem>,
    pub stock_levels: Vec<StockLevel>,
    pub lots: Vec<LotGroup>,
    pub recent_movements: Vec<Movement>,
    pub active_reservations: Vec<Reservation>,
}

pub fn detail(r: &Reader, id: i64) -> Result<ItemDetail> {
    let item = get(r, id)?;
    let suppliers = suppliers::links_of_item(r, id)?;
    let stock_levels = warehouses::levels_for_item(r, id)?;
    let lots = lots_of_item(r, &item)?;
    let recent_movements = crate::movements::recent_for_item(r, id, 20)?;
    let active_reservations = crate::reservations::active_for_item(r, id)?;
    Ok(ItemDetail {
        item,
        suppliers,
        stock_levels,
        lots,
        recent_movements,
        active_reservations,
    })
}

/// A stock item that is active, for movements and transfers.
pub fn active(r: &Reader, id: i64) -> Result<StockItem> {
    active_item(r, id)
}

/// The date part of an instant, for logs.
#[allow(dead_code)]
pub fn day_of(instant: Instant) -> Date {
    let text = instant.to_string();
    Date::parse(&text[..10]).unwrap_or_else(|_| Date::parse("1970-01-01").expect("epoch"))
}

/// The total value of the stock of one item in one warehouse (for tests and checks).
#[allow(dead_code)]
pub fn stock_value(r: &Reader, item_id: i64, warehouse_id: i64) -> Result<Dec4> {
    let item = get(r, item_id)?;
    let on_hand: Dec4 = r
        .query_row(
            "SELECT quantity_on_hand FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
            params![warehouse_id, item_id],
            |x| x.get(0),
        )
        .optional()?
        .unwrap_or(Dec4::ZERO);
    let cost = item.default_cost.unwrap_or(Dec4::ZERO);
    on_hand.mul_round(cost, currency_decimals(&item.currency_code))
}
