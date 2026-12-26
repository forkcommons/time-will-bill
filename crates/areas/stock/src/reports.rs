//! Stock reports: valuation (first in, first out layers), turnover, movement history, low stock
//! and the report dashboard.

use std::collections::BTreeMap;

use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Dec4, Instant, Reader, Result, currency_decimals};

use crate::movements::{self, Movement, MovementFilter, Pagination, pagination};
use crate::util::office_currency;

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct WarehouseValue {
    pub warehouse_id: i64,
    pub warehouse_name: String,
    pub warehouse_code: String,
    pub value: Dec4,
    pub currency: String,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct CategoryValue {
    pub category: String,
    pub value: Dec4,
    pub currency: String,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct ValuationItem {
    pub item_id: i64,
    pub sku: String,
    pub name: String,
    pub category: Option<String>,
    pub warehouse_id: i64,
    pub warehouse_name: String,
    pub warehouse_code: String,
    pub quantity: Dec4,
    pub cost: Dec4,
    pub value: Dec4,
    pub currency: String,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct ValuationReport {
    pub total_value: Dec4,
    pub by_warehouse: BTreeMap<String, WarehouseValue>,
    pub by_category: BTreeMap<String, CategoryValue>,
    pub item_details: Vec<ValuationItem>,
    pub currency: String,
    pub warehouse_id: Option<i64>,
    pub category: Option<String>,
}

struct ItemHead {
    id: i64,
    sku: String,
    name: String,
    category: Option<String>,
    currency: String,
}

struct WarehouseHead {
    id: i64,
    name: String,
    code: String,
}

fn warehouse_key(w: &WarehouseHead) -> String {
    format!("{} ({})", w.name, w.code)
}

fn add_warehouse(
    by_warehouse: &mut BTreeMap<String, WarehouseValue>,
    warehouse: &WarehouseHead,
    value: Dec4,
    currency: &str,
) -> Result<()> {
    let entry = by_warehouse
        .entry(warehouse_key(warehouse))
        .or_insert_with(|| WarehouseValue {
            warehouse_id: warehouse.id,
            warehouse_name: warehouse.name.clone(),
            warehouse_code: warehouse.code.clone(),
            value: Dec4::ZERO,
            currency: currency.to_owned(),
        });
    entry.value = entry.value.add(value)?;
    Ok(())
}

fn add_category(
    by_category: &mut BTreeMap<String, CategoryValue>,
    category: Option<&str>,
    value: Dec4,
    currency: &str,
) -> Result<()> {
    let key = category.unwrap_or("Uncategorized").to_owned();
    let entry = by_category
        .entry(key.clone())
        .or_insert_with(|| CategoryValue {
            category: key,
            value: Dec4::ZERO,
            currency: currency.to_owned(),
        });
    entry.value = entry.value.add(value)?;
    Ok(())
}

/// Total stock value. With valuation layers it counts the layers; without any layer, it counts stock
/// times the default cost.
pub fn valuation(
    r: &Reader,
    warehouse_id: Option<i64>,
    category: Option<&str>,
    currency_code: Option<&str>,
) -> Result<ValuationReport> {
    let category = category.map(str::trim).filter(|c| !c.is_empty());
    let currency_code = currency_code.map(str::trim).filter(|c| !c.is_empty());
    let lots_exist: Option<i64> = r
        .query_row("SELECT id FROM stock_lots LIMIT 1", [], |x| x.get(0))
        .optional()?;

    let mut total_value = Dec4::ZERO;
    let mut by_warehouse: BTreeMap<String, WarehouseValue> = BTreeMap::new();
    let mut by_category: BTreeMap<String, CategoryValue> = BTreeMap::new();
    let mut item_details: Vec<ValuationItem> = Vec::new();

    if lots_exist.is_some() {
        struct Agg {
            item: ItemHead,
            warehouse: WarehouseHead,
            quantity: Dec4,
            value: Dec4,
        }
        let mut q = r.prepare(
            "SELECT l.quantity_on_hand, l.unit_cost, i.id, i.sku, i.name, i.category, i.currency_code,
                 w.id, w.name, w.code
             FROM stock_lots l
             JOIN stock_items i ON i.id = l.stock_item_id
             JOIN warehouses w ON w.id = l.warehouse_id
             WHERE i.is_active = 1 AND i.is_trackable = 1 AND l.quantity_on_hand > 0
               AND (?1 IS NULL OR l.warehouse_id = ?1)
               AND (?2 IS NULL OR i.category = ?2)
               AND (?3 IS NULL OR i.currency_code = ?3)
             ORDER BY i.id, w.id, l.id",
        )?;
        let rows = q.query_map(params![warehouse_id, category, currency_code], |row| {
            Ok((
                row.get::<_, Dec4>(0)?,
                row.get::<_, Dec4>(1)?,
                ItemHead {
                    id: row.get(2)?,
                    sku: row.get(3)?,
                    name: row.get(4)?,
                    category: row.get(5)?,
                    currency: row.get(6)?,
                },
                WarehouseHead {
                    id: row.get(7)?,
                    name: row.get(8)?,
                    code: row.get(9)?,
                },
            ))
        })?;
        let mut agg: BTreeMap<(i64, i64), Agg> = BTreeMap::new();
        for row in rows {
            let (quantity, cost, item, warehouse) = row?;
            let decimals = currency_decimals(&item.currency);
            let value = quantity.mul_round(cost, decimals)?;
            total_value = total_value.add(value)?;
            add_warehouse(&mut by_warehouse, &warehouse, value, &item.currency)?;
            add_category(
                &mut by_category,
                item.category.as_deref(),
                value,
                &item.currency,
            )?;
            let key = (item.id, warehouse.id);
            let entry = agg.entry(key).or_insert_with(|| Agg {
                item: ItemHead {
                    id: item.id,
                    sku: item.sku.clone(),
                    name: item.name.clone(),
                    category: item.category.clone(),
                    currency: item.currency.clone(),
                },
                warehouse: WarehouseHead {
                    id: warehouse.id,
                    name: warehouse.name.clone(),
                    code: warehouse.code.clone(),
                },
                quantity: Dec4::ZERO,
                value: Dec4::ZERO,
            });
            entry.quantity = entry.quantity.add(quantity)?;
            entry.value = entry.value.add(value)?;
        }
        for agg in agg.into_values() {
            let cost = if agg.quantity > Dec4::ZERO {
                agg.value.div_to(agg.quantity, 4)?
            } else {
                Dec4::ZERO
            };
            item_details.push(ValuationItem {
                item_id: agg.item.id,
                sku: agg.item.sku,
                name: agg.item.name,
                category: agg.item.category,
                warehouse_id: agg.warehouse.id,
                warehouse_name: agg.warehouse.name,
                warehouse_code: agg.warehouse.code,
                quantity: agg.quantity,
                cost,
                value: agg.value,
                currency: agg.item.currency,
            });
        }
    } else {
        let mut q = r.prepare(
            "SELECT ws.quantity_on_hand, i.id, i.sku, i.name, i.category, i.currency_code, i.default_cost,
                 w.id, w.name, w.code
             FROM warehouse_stock ws
             JOIN stock_items i ON i.id = ws.stock_item_id
             JOIN warehouses w ON w.id = ws.warehouse_id
             WHERE i.is_active = 1 AND i.is_trackable = 1 AND ws.quantity_on_hand > 0
               AND (?1 IS NULL OR ws.warehouse_id = ?1)
               AND (?2 IS NULL OR i.category = ?2)
               AND (?3 IS NULL OR i.currency_code = ?3)
             ORDER BY i.id, w.id, ws.id",
        )?;
        let rows = q.query_map(params![warehouse_id, category, currency_code], |row| {
            Ok((
                row.get::<_, Dec4>(0)?,
                ItemHead {
                    id: row.get(1)?,
                    sku: row.get(2)?,
                    name: row.get(3)?,
                    category: row.get(4)?,
                    currency: row.get(5)?,
                },
                row.get::<_, Option<Dec4>>(6)?,
                WarehouseHead {
                    id: row.get(7)?,
                    name: row.get(8)?,
                    code: row.get(9)?,
                },
            ))
        })?;
        for row in rows {
            let (quantity, item, default_cost, warehouse) = row?;
            let cost = default_cost.unwrap_or(Dec4::ZERO);
            let decimals = currency_decimals(&item.currency);
            let value = quantity.mul_round(cost, decimals)?;
            total_value = total_value.add(value)?;
            add_warehouse(&mut by_warehouse, &warehouse, value, &item.currency)?;
            add_category(
                &mut by_category,
                item.category.as_deref(),
                value,
                &item.currency,
            )?;
            item_details.push(ValuationItem {
                item_id: item.id,
                sku: item.sku,
                name: item.name,
                category: item.category,
                warehouse_id: warehouse.id,
                warehouse_name: warehouse.name,
                warehouse_code: warehouse.code,
                quantity,
                cost,
                value,
                currency: item.currency,
            });
        }
    }
    Ok(ValuationReport {
        total_value,
        by_warehouse,
        by_category,
        item_details,
        currency: currency_code.unwrap_or("EUR").to_owned(),
        warehouse_id,
        category: category.map(str::to_owned),
    })
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct TurnoverItem {
    pub item_id: i64,
    pub sku: String,
    pub name: String,
    pub quantity_sold: Dec4,
    pub avg_stock: Dec4,
    pub turnover_rate: Dec4,
    pub days_on_hand: Dec4,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct TurnoverReport {
    pub start_date: Instant,
    pub end_date: Instant,
    pub items: Vec<TurnoverItem>,
}

/// How many times the stock of each item turned over in the period.
pub fn turnover(
    r: &Reader,
    start_date: Option<Instant>,
    end_date: Option<Instant>,
    item_id: Option<i64>,
) -> Result<TurnoverReport> {
    let end_date = end_date.unwrap_or_else(|| r.now());
    let start_date = start_date.unwrap_or_else(|| end_date.add_seconds(-365 * 86_400));
    let days = end_date
        .unix()
        .saturating_sub(start_date.unix())
        .div_euclid(86_400);
    let mut q = r.prepare(
        "SELECT stock_item_id, quantity FROM stock_movements
         WHERE moved_at >= ?1 AND moved_at <= ?2 AND movement_type IN ('sale', 'usage', 'consumption')
           AND (?3 IS NULL OR stock_item_id = ?3)
         ORDER BY id",
    )?;
    let rows = q.query_map(params![start_date, end_date, item_id], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, Dec4>(1)?))
    })?;
    let mut sold: BTreeMap<i64, Dec4> = BTreeMap::new();
    for row in rows {
        let (id, quantity) = row?;
        let total = sold.entry(id).or_insert(Dec4::ZERO);
        *total = total.add(crate::util::abs(quantity)?)?;
    }
    let mut items = Vec::new();
    for (id, quantity_sold) in sold {
        let Some((sku, name)): Option<(String, String)> = r
            .query_row(
                "SELECT sku, name FROM stock_items WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?
        else {
            continue;
        };
        let avg_stock: Dec4 = r
            .query_row(
                "SELECT quantity_on_hand FROM warehouse_stock WHERE stock_item_id = ?1 ORDER BY id LIMIT 1",
                [id],
                |x| x.get(0),
            )
            .optional()?
            .unwrap_or(Dec4::ZERO);
        let (rate, days_on_hand) = if avg_stock > Dec4::ZERO && days > 0 {
            let rate = quantity_sold.div_to(avg_stock, 4)?;
            let days_on_hand = if rate > Dec4::ZERO {
                Dec4::from_int(days)?.div_to(rate, 2)?
            } else {
                Dec4::ZERO
            };
            (rate, days_on_hand)
        } else {
            (Dec4::ZERO, Dec4::ZERO)
        };
        items.push(TurnoverItem {
            item_id: id,
            sku,
            name,
            quantity_sold,
            avg_stock,
            turnover_rate: rate,
            days_on_hand,
        });
    }
    items.sort_by(|a, b| {
        b.turnover_rate
            .cmp(&a.turnover_rate)
            .then(a.item_id.cmp(&b.item_id))
    });
    Ok(TurnoverReport {
        start_date,
        end_date,
        items,
    })
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct MovementHistoryRow {
    pub id: i64,
    pub date: Instant,
    pub item_id: i64,
    pub item_sku: Option<String>,
    pub item_name: Option<String>,
    pub warehouse_id: i64,
    pub warehouse_name: Option<String>,
    pub quantity: Dec4,
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub movement_type: String,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub unit_cost: Option<Dec4>,
    pub reason: Option<String>,
    pub moved_by_username: Option<String>,
    pub is_devalued: bool,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct MovementHistoryReport {
    pub movements: Vec<MovementHistoryRow>,
    pub total_movements: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pagination: Option<Pagination>,
}

fn reference_text(m: &Movement) -> Option<String> {
    let parts: Vec<String> = [
        m.reference_type.clone().unwrap_or_default(),
        m.reference_id.map(|id| id.to_string()).unwrap_or_default(),
    ]
    .into_iter()
    .filter(|p| !p.is_empty())
    .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("#"))
    }
}

fn history_row(m: Movement) -> MovementHistoryRow {
    let reference = reference_text(&m);
    MovementHistoryRow {
        id: m.id,
        date: m.moved_at,
        item_id: m.stock_item_id,
        item_sku: m.stock_item_sku,
        item_name: m.stock_item_name,
        warehouse_id: m.warehouse_id,
        warehouse_name: m.warehouse_name,
        quantity: m.quantity,
        movement_type: m.movement_type,
        reference,
        notes: m.notes,
        unit_cost: m.unit_cost,
        reason: m.reason,
        moved_by_username: m.moved_by_username,
        is_devalued: m.is_devalued,
    }
}

/// Movement history, paged only when both `page` and `per_page` are given (as the old report).
pub fn movement_history(
    r: &Reader,
    user: &twb_core::User,
    filter: &MovementFilter,
    page: Option<u32>,
    per_page: Option<u32>,
) -> Result<MovementHistoryReport> {
    match (page, per_page) {
        (Some(page), Some(per_page)) => {
            let per_page = per_page.clamp(1, 100);
            let query = twb_core::ListQuery {
                page: Some(page),
                per_page: Some(per_page),
                sort: None,
                q: None,
            };
            let result = movements::page(r, user, filter, &query)?;
            let total = result.total;
            let rows = result.items.into_iter().map(history_row).collect();
            Ok(MovementHistoryReport {
                movements: rows,
                total_movements: total,
                pagination: Some(pagination(page.max(1), per_page, total)),
            })
        }
        _ => {
            let all = movements::all(r, filter)?;
            let total = all.len() as i64;
            Ok(MovementHistoryReport {
                movements: all.into_iter().map(history_row).collect(),
                total_movements: total,
                pagination: None,
            })
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct LowStockRow {
    pub item_id: i64,
    pub item_sku: String,
    pub item_name: String,
    pub warehouse_id: i64,
    pub warehouse_code: Option<String>,
    pub warehouse_name: Option<String>,
    pub quantity_on_hand: Dec4,
    pub reorder_point: Dec4,
    pub reorder_quantity: Dec4,
    pub shortfall: Dec4,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct LowStockReport {
    pub items: Vec<LowStockRow>,
}

/// Items of an active, trackable kind with a reorder point, below it in a warehouse.
pub fn low_stock(r: &Reader, warehouse_id: Option<i64>) -> Result<LowStockReport> {
    let mut q = r.prepare(
        "SELECT i.id, i.sku, i.name, ws.warehouse_id, w.code, w.name, ws.quantity_on_hand,
             i.reorder_point, coalesce(i.reorder_quantity, 0)
         FROM warehouse_stock ws
         JOIN stock_items i ON i.id = ws.stock_item_id
         JOIN warehouses w ON w.id = ws.warehouse_id
         WHERE i.is_active = 1 AND i.is_trackable = 1 AND i.reorder_point IS NOT NULL AND i.reorder_point > 0
           AND ws.quantity_on_hand < i.reorder_point
           AND (?1 IS NULL OR ws.warehouse_id = ?1)
         ORDER BY i.id, ws.warehouse_id",
    )?;
    let rows = q.query_map([warehouse_id], |row| {
        let on_hand: Dec4 = row.get(6)?;
        let reorder_point: Dec4 = row.get(7)?;
        Ok(LowStockRow {
            item_id: row.get(0)?,
            item_sku: row.get(1)?,
            item_name: row.get(2)?,
            warehouse_id: row.get(3)?,
            warehouse_code: row.get(4)?,
            warehouse_name: row.get(5)?,
            quantity_on_hand: on_hand,
            reorder_point,
            reorder_quantity: row.get(8)?,
            shortfall: reorder_point.sub(on_hand).map_err(to_sql)?,
        })
    })?;
    Ok(LowStockReport {
        items: rows.collect::<twb_core::rusqlite::Result<_>>()?,
    })
}

fn to_sql(e: twb_core::Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct Dashboard {
    pub total_items: i64,
    pub total_warehouses: i64,
    pub total_value: Dec4,
    pub low_stock_count: i64,
    pub currency: String,
}

/// The numbers of the report start page.
pub fn dashboard(r: &Reader) -> Result<Dashboard> {
    let total_items: i64 = r.query_row(
        "SELECT count(*) FROM stock_items WHERE is_active = 1",
        [],
        |x| x.get(0),
    )?;
    let total_warehouses: i64 = r.query_row(
        "SELECT count(*) FROM warehouses WHERE is_active = 1",
        [],
        |x| x.get(0),
    )?;
    let total_value = valuation(r, None, None, None)?.total_value;
    let low_stock_count: i64 = r.query_row(
        "SELECT count(DISTINCT ws.stock_item_id) FROM warehouse_stock ws
         JOIN stock_items i ON i.id = ws.stock_item_id
         WHERE i.is_active = 1 AND i.is_trackable = 1 AND i.reorder_point IS NOT NULL AND i.reorder_point > 0
           AND ws.quantity_on_hand < i.reorder_point",
        [],
        |x| x.get(0),
    )?;
    Ok(Dashboard {
        total_items,
        total_warehouses,
        total_value,
        low_stock_count,
        currency: office_currency(r)?,
    })
}
