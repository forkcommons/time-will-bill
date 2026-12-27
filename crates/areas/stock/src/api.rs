//! The doors of the stock area: stock items, warehouses, stock levels, movements, transfers,
//! adjustments, suppliers, purchase orders, reservations, reports and exports.

use std::collections::BTreeMap;

use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Value, json};
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{
    Ctx, Date, Dec4, Error, Json, ListQuery, Page, Path, Query, Result, currency_decimals, files,
};

use crate::items::{self, ItemDetail, NewItem, StockItem};
use crate::movements::{self, MovementFilter, MovementInput, TransferFilter, pagination};
use crate::pdf;
use crate::purchase::{self, NewLine, NewOrder, OrderEdit, ReceiveLine};
use crate::reports;
use crate::reservations::{self, ReservationFilter};
use crate::suppliers::{self, LinkInput, NewSupplier, SupplierEdit};
use crate::util::{
    field, field_bool, field_change, field_dec, field_i64, field_text, has, query_flag, range,
};
use crate::warehouses::{self, NewWarehouse, WarehouseEdit};

type Q = BTreeMap<String, String>;

fn q_text(q: &Q, key: &str) -> Option<String> {
    q.get(key)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn q_i64(q: &Q, key: &str) -> Option<i64> {
    q.get(key).and_then(|s| s.trim().parse::<i64>().ok())
}

fn q_u32(q: &Q, key: &str) -> Option<u32> {
    q.get(key).and_then(|s| s.trim().parse::<u32>().ok())
}

fn list_query(q: &Q) -> ListQuery {
    ListQuery {
        page: q_u32(q, "page"),
        per_page: q_u32(q, "per_page"),
        sort: q_text(q, "sort"),
        q: q_text(q, "q"),
    }
}

fn paged<T: serde::Serialize>(page: Page<T>) -> Result<Value> {
    let pager = pagination(page.page, page.per_page, page.total);
    let mut value = serde_json::to_value(&page)?;
    value["pagination"] = serde_json::to_value(&pager)?;
    Ok(value)
}

fn stamp(r: &twb_core::Reader) -> String {
    r.today()
        .map(|d| d.format("%Y%m%d"))
        .unwrap_or_else(|_| "19700101".to_owned())
}

/// Set the money numbers under `key` to `null` for a person who may not see costs. Used where the
/// old reply named a money amount `value`, a name too common to hide in every area.
fn hide_key(value: &mut Value, key: &str, see: bool) {
    if see {
        return;
    }
    match value {
        Value::Object(map) => {
            for (name, v) in map.iter_mut() {
                if name == key {
                    *v = Value::Null;
                } else {
                    hide_key(v, key, see);
                }
            }
        }
        Value::Array(list) => {
            for v in list {
                hide_key(v, key, see);
            }
        }
        _ => {}
    }
}

fn forbidden(message: &str) -> Error {
    Error::new(StatusCode::FORBIDDEN, "forbidden", message)
}

/// The money of a purchase order is a cost: `null` without `see_costs`.
fn hide_order_costs(value: &mut Value, see_costs: bool) {
    if see_costs {
        return;
    }
    for key in [
        "unit_cost",
        "line_total",
        "subtotal",
        "tax_amount",
        "shipping_cost",
        "total_amount",
    ] {
        hide_key(value, key, false);
    }
}

// ---------------------------------------------------------------------------
// Stock items
// ---------------------------------------------------------------------------

fn item_fields(body: &Value) -> Result<NewItem> {
    let mut missing = Vec::new();
    if field_text(body, "sku").is_none() {
        missing.push("sku");
    }
    if field_text(body, "name").is_none() {
        missing.push("name");
    }
    if !missing.is_empty() {
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            missing.join(", ")
        )));
    }
    Ok(NewItem {
        sku: field_text(body, "sku").unwrap_or_default(),
        name: field_text(body, "name").unwrap_or_default(),
        description: field_text(body, "description"),
        category: field_text(body, "category"),
        unit: field_text(body, "unit").unwrap_or_else(|| "pcs".to_owned()),
        default_cost: field_dec(body, "default_cost")?,
        default_price: field_dec(body, "default_price")?,
        currency_code: match field_text(body, "currency_code") {
            Some(code) => code,
            None => "EUR".to_owned(),
        },
        barcode: field_text(body, "barcode"),
        is_active: field_bool(body, "is_active").unwrap_or(true),
        is_trackable: field_bool(body, "is_trackable").unwrap_or(true),
        reorder_point: field_dec(body, "reorder_point")?,
        reorder_quantity: field_dec(body, "reorder_quantity")?,
        supplier: field_text(body, "supplier"),
        supplier_sku: field_text(body, "supplier_sku"),
        image_url: field_text(body, "image_url"),
        notes: field_text(body, "notes"),
        links: parse_links(body)?,
    })
}

fn parse_links(body: &Value) -> Result<Vec<LinkInput>> {
    let Some(list) = field(body, "suppliers").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut links = Vec::new();
    for entry in list {
        let Some(supplier_id) = field_i64(entry, "supplier_id")? else {
            return Err(Error::field("suppliers", "Supplier is required"));
        };
        let moq = field(entry, "minimum_order_quantity").or_else(|| field(entry, "supplier_moq"));
        let lead = field(entry, "lead_time_days").or_else(|| field(entry, "supplier_lead_time"));
        let preferred = field_bool(entry, "is_preferred")
            .or_else(|| field_bool(entry, "supplier_preferred"))
            .unwrap_or(false);
        links.push(LinkInput {
            id: field_i64(entry, "id")?,
            supplier_id,
            supplier_sku: field_text(entry, "supplier_sku"),
            supplier_name: field_text(entry, "supplier_name"),
            unit_cost: field_dec(entry, "unit_cost")?,
            minimum_order_quantity: crate::util::parse_dec(moq, "minimum_order_quantity")?,
            lead_time_days: crate::util::parse_i64(lead, "lead_time_days")?,
            is_preferred: preferred,
            notes: field_text(entry, "notes"),
        });
    }
    Ok(links)
}

pub async fn list_items(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let search = q_text(&q, "search").or_else(|| q_text(&q, "q"));
    let category = q_text(&q, "category");
    let active_only = if let Some(flag) = query_flag(&q, "active") {
        flag
    } else {
        query_flag(&q, "active_only").unwrap_or(true)
    };
    let low_stock = query_flag(&q, "low_stock").unwrap_or(false);
    let mut query = list_query(&q);
    query.q = search;
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| {
            items::page(
                r,
                &user,
                query.q.as_deref(),
                category.as_deref(),
                active_only,
                low_stock,
                &query,
            )
        })
        .await?;
    Ok(Json(paged(page)?))
}

pub async fn get_item(c: Ctx, Path(id): Path<i64>) -> Result<Json<ItemDetail>> {
    let detail = c.read(move |r| items::detail(r, id)).await?;
    Ok(Json(detail))
}

pub async fn create_item(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let new = item_fields(&body)?;
    let item = c.write(move |tx| items::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Stock item created successfully", "item": item})),
    ))
}

fn item_edit(body: &Value) -> Result<items::ItemEdit> {
    let mut edit = items::ItemEdit {
        sku: has(body, "sku").then(|| field_text(body, "sku").unwrap_or_default()),
        name: has(body, "name").then(|| field_text(body, "name").unwrap_or_default()),
        description: field_change(body, "description"),
        category: field_change(body, "category"),
        unit: has(body, "unit").then(|| field_text(body, "unit").unwrap_or_default()),
        currency_code: has(body, "currency_code")
            .then(|| field_text(body, "currency_code").unwrap_or_default()),
        barcode: field_change(body, "barcode"),
        supplier: field_change(body, "supplier"),
        supplier_sku: field_change(body, "supplier_sku"),
        image_url: field_change(body, "image_url"),
        notes: field_change(body, "notes"),
        ..items::ItemEdit::default()
    };
    if has(body, "default_cost") {
        edit.default_cost = Some(field_dec(body, "default_cost")?);
    }
    if has(body, "default_price") {
        edit.default_price = Some(field_dec(body, "default_price")?);
    }
    if has(body, "reorder_point") {
        edit.reorder_point = Some(field_dec(body, "reorder_point")?);
    }
    if has(body, "reorder_quantity") {
        edit.reorder_quantity = Some(field_dec(body, "reorder_quantity")?);
    }
    if has(body, "is_active") {
        edit.is_active = field_bool(body, "is_active");
    }
    if has(body, "is_trackable") {
        edit.is_trackable = field_bool(body, "is_trackable");
    }
    if has(body, "suppliers") {
        edit.links = Some(parse_links(body)?);
    }
    Ok(edit)
}

pub async fn update_item(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let mut edit = item_edit(&body)?;
    // A hidden price or cost comes back as null, an empty text or "0": sending that back must not
    // erase the stored value.
    let hidden_number = |key: &str| match field(&body, key) {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => {
            let text = s.trim();
            text.is_empty() || Dec4::parse(text).map(|v| v.is_zero()).unwrap_or(false)
        }
        Some(Value::Number(n)) => Dec4::parse(&n.to_string())
            .map(|v| v.is_zero())
            .unwrap_or(false),
        Some(_) => false,
    };
    if !user.see_prices() && hidden_number("default_price") {
        edit.default_price = None;
    }
    if !user.see_costs() && hidden_number("default_cost") {
        edit.default_cost = None;
    }
    let item = c
        .write(move |tx| {
            if !user.see_costs()
                && let Some(links) = &mut edit.links
            {
                let old = suppliers::links_of_item(tx, id)?;
                for link in links.iter_mut() {
                    let hidden = link.unit_cost.is_none_or(|v| v.is_zero());
                    if !hidden {
                        continue;
                    }
                    if let Some(link_id) = link.id {
                        let old_link = old
                            .iter()
                            .find(|o| o.id == link_id)
                            .ok_or_else(|| Error::field("suppliers", "Supplier link not found."))?;
                        link.unit_cost = old_link.unit_cost;
                    }
                }
            }
            items::update(tx, id, edit)
        })
        .await?;
    Ok(Json(
        json!({"message": "Stock item updated successfully", "item": item}),
    ))
}

pub async fn delete_item(c: Ctx, Path(id): Path<i64>, Query(q): Query<Q>) -> Result<Json<Value>> {
    let hard = query_flag(&q, "hard").unwrap_or(false);
    if hard {
        c.write(move |tx| items::delete(tx, id)).await?;
        Ok(Json(json!({"message": "Stock item deleted successfully"})))
    } else {
        let item = c.write(move |tx| items::deactivate(tx, id)).await?;
        Ok(Json(
            json!({"message": "Stock item deactivated successfully", "item": item}),
        ))
    }
}

pub async fn item_availability(
    c: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<Q>,
) -> Result<Json<Value>> {
    let warehouse_id = q_i64(&q, "warehouse_id");
    let value = c
        .read(move |r| {
            let item = items::get(r, id)?;
            let rows = items::availability(r, id, warehouse_id)?;
            Ok(json!({
                "item_id": id,
                "item_sku": item.sku,
                "item_name": item.name,
                "availability": rows,
            }))
        })
        .await?;
    Ok(Json(value))
}

pub async fn screen_item_availability(
    c: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<Q>,
) -> Result<Json<Value>> {
    let warehouse_id = q_i64(&q, "warehouse_id");
    let value = c
        .read(move |r| {
            let item = items::get(r, id)?;
            let rows = items::availability(r, id, warehouse_id)?;
            let availability: Vec<Value> = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "warehouse_id": row.warehouse_id,
                        "warehouse_code": row.warehouse_code,
                        "warehouse_name": row.warehouse_name,
                        "quantity_available": row.quantity_available,
                    })
                })
                .collect();
            Ok(json!({
                "item_id": id,
                "item_sku": item.sku,
                "item_name": item.name,
                "availability": availability,
            }))
        })
        .await?;
    Ok(Json(value))
}

pub async fn search_items(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let search = q_text(&q, "search");
    let active_only = query_flag(&q, "active_only").unwrap_or(true);
    let rows = c
        .read(move |r| items::search(r, search.as_deref(), active_only))
        .await?;
    Ok(Json(json!({"items": rows})))
}

pub async fn choices(c: Ctx) -> Result<Json<Value>> {
    c.user()?;
    let value = c
        .read(|r| {
            let mut q = r.prepare(
                "SELECT DISTINCT category FROM stock_items WHERE category IS NOT NULL AND category <> ''
                 ORDER BY category",
            )?;
            let categories: Vec<String> = q
                .query_map([], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            let mut q = r.prepare(
                "SELECT DISTINCT currency_code FROM stock_items WHERE currency_code IS NOT NULL
                 ORDER BY currency_code",
            )?;
            let currencies: Vec<String> = q
                .query_map([], |x| x.get(0))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            let items = items::all_for_choices(r)?;
            let mut q = r.prepare("SELECT id, code, name FROM suppliers WHERE is_active = 1 ORDER BY name")?;
            let suppliers: Vec<Value> = q
                .query_map([], |x| Ok(json!({"id": x.get::<_, i64>(0)?, "code": x.get::<_, String>(1)?, "name": x.get::<_, String>(2)?})))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            let mut q = r.prepare("SELECT id, code, name FROM warehouses WHERE is_active = 1 ORDER BY code")?;
            let warehouses: Vec<Value> = q
                .query_map([], |x| Ok(json!({"id": x.get::<_, i64>(0)?, "code": x.get::<_, String>(1)?, "name": x.get::<_, String>(2)?})))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            let mut q = r.prepare("SELECT id, name FROM projects WHERE status = 'active' ORDER BY name")?;
            let projects: Vec<Value> = q
                .query_map([], |x| Ok(json!({"id": x.get::<_, i64>(0)?, "name": x.get::<_, String>(1)?})))?
                .collect::<twb_core::rusqlite::Result<_>>()?;
            Ok(json!({
                "categories": categories,
                "currencies": currencies,
                "items": items,
                "suppliers": suppliers,
                "warehouses": warehouses,
                "projects": projects,
            }))
        })
        .await?;
    Ok(Json(value))
}

// ---------------------------------------------------------------------------
// Warehouses
// ---------------------------------------------------------------------------

pub async fn list_warehouses(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let search = q_text(&q, "search").or_else(|| q_text(&q, "q"));
    let active_only = if let Some(flag) = query_flag(&q, "active") {
        flag
    } else {
        query_flag(&q, "active_only").unwrap_or(true)
    };
    let mut query = list_query(&q);
    query.q = search.clone();
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| warehouses::page(r, &user, search.as_deref(), active_only, &query))
        .await?;
    Ok(Json(paged(page)?))
}

pub async fn get_warehouse(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let warehouse = c.read(move |r| warehouses::get(r, id)).await?;
    Ok(Json(json!({"warehouse": warehouse})))
}

pub async fn create_warehouse(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let mut missing = Vec::new();
    if field_text(&body, "code").is_none() {
        missing.push("code");
    }
    if field_text(&body, "name").is_none() {
        missing.push("name");
    }
    if !missing.is_empty() {
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            missing.join(", ")
        )));
    }
    let new = NewWarehouse {
        name: field_text(&body, "name").unwrap_or_default(),
        code: field_text(&body, "code").unwrap_or_default(),
        address: field_text(&body, "address"),
        contact_person: field_text(&body, "contact_person"),
        contact_email: field_text(&body, "contact_email"),
        contact_phone: field_text(&body, "contact_phone"),
        is_active: field_bool(&body, "is_active").unwrap_or(true),
        notes: field_text(&body, "notes"),
    };
    let warehouse = c
        .write(move |tx| warehouses::create(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Warehouse created successfully", "warehouse": warehouse})),
    ))
}

pub async fn update_warehouse(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let edit = WarehouseEdit {
        code: field_text(&body, "code"),
        name: field_text(&body, "name"),
        address: field_change(&body, "address"),
        contact_person: field_change(&body, "contact_person"),
        contact_email: field_change(&body, "contact_email"),
        contact_phone: field_change(&body, "contact_phone"),
        is_active: field_bool(&body, "is_active"),
        notes: field_change(&body, "notes"),
    };
    let warehouse = c.write(move |tx| warehouses::update(tx, id, edit)).await?;
    Ok(Json(
        json!({"message": "Warehouse updated successfully", "warehouse": warehouse}),
    ))
}

pub async fn delete_warehouse(
    c: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<Q>,
) -> Result<Json<Value>> {
    let hard = query_flag(&q, "hard").unwrap_or(false);
    if hard {
        c.write(move |tx| warehouses::hard_delete(tx, id)).await?;
        Ok(Json(json!({"message": "Warehouse deleted successfully"})))
    } else {
        let warehouse = c.write(move |tx| warehouses::deactivate(tx, id)).await?;
        Ok(Json(
            json!({"message": "Warehouse deactivated successfully", "warehouse": warehouse}),
        ))
    }
}

// ---------------------------------------------------------------------------
// Stock levels
// ---------------------------------------------------------------------------

pub async fn stock_levels(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let warehouse_id = q_i64(&q, "warehouse_id");
    let stock_item_id = q_i64(&q, "stock_item_id").or_else(|| q_i64(&q, "item_id"));
    let category = q_text(&q, "category");
    let low_stock = query_flag(&q, "low_stock").unwrap_or(false);
    let page = q_u32(&q, "page");
    let per_page = q_u32(&q, "per_page");
    let value = c
        .read(move |r| {
            let all = warehouses::levels(
                r,
                warehouse_id,
                stock_item_id,
                category.as_deref(),
                low_stock,
            )?;
            let total = all.len() as i64;
            let (rows, page_no, size) = match (page, per_page) {
                (Some(page), Some(per_page)) => {
                    let size = per_page.clamp(1, 100);
                    let page_no = page.max(1);
                    let start = (usize::try_from(page_no - 1).unwrap_or(0)) * (size as usize);
                    let rows: Vec<_> = all.into_iter().skip(start).take(size as usize).collect();
                    (rows, page_no, size)
                }
                _ => (all, 1, u32::try_from(total.max(1)).unwrap_or(100)),
            };
            let pager = pagination(page_no, size, total);
            Ok(json!({
                "stock_levels": rows,
                "items": rows,
                "total": total,
                "page": page_no,
                "per_page": size,
                "pagination": pager,
            }))
        })
        .await?;
    Ok(Json(value))
}

pub async fn export_stock_levels(c: Ctx, Query(q): Query<Q>) -> Result<Response> {
    let user = c.user()?;
    let warehouse_id = q_i64(&q, "warehouse_id");
    let category = q_text(&q, "category");
    let low_stock = query_flag(&q, "low_stock").unwrap_or(false);
    let (rows, delimiter, name) = c
        .read(move |r| {
            let rows = warehouses::levels(r, warehouse_id, None, category.as_deref(), low_stock)?;
            Ok((
                rows,
                crate::util::export_delimiter(r),
                format!("stock-levels-{}", stamp(r)),
            ))
        })
        .await?;
    let mut table = Table::new(
        "Stock levels",
        vec![
            Column::new("warehouse_code", "warehouse_code"),
            Column::new("warehouse_name", "warehouse_name"),
            Column::new("sku", "sku"),
            Column::new("item_name", "item_name"),
            Column::new("quantity_on_hand", "quantity_on_hand"),
            Column::new("quantity_reserved", "quantity_reserved"),
            Column::new("quantity_available", "quantity_available"),
            Column::new("location", "location"),
            Column::new("category", "category"),
        ],
    );
    for level in rows {
        table.row(vec![
            level.warehouse.code.into(),
            level.warehouse.name.into(),
            level.stock_item.sku.into(),
            level.stock_item.name.into(),
            level.quantity_on_hand.into(),
            level.quantity_reserved.into(),
            level.quantity_available.into(),
            level.location.into(),
            level.stock_item.category.into(),
        ]);
    }
    table.download(&user, ExportFormat::Csv, &name, delimiter)
}

// ---------------------------------------------------------------------------
// Movements and adjustments
// ---------------------------------------------------------------------------

fn movement_filter(q: &Q) -> MovementFilter {
    let (from, to) = range(
        q_text(q, "date_from").as_deref(),
        q_text(q, "date_to").as_deref(),
    );
    MovementFilter {
        item_id: q_i64(q, "item_id").or_else(|| q_i64(q, "stock_item_id")),
        warehouse_id: q_i64(q, "warehouse_id"),
        movement_type: q_text(q, "movement_type").or_else(|| q_text(q, "type")),
        reference_type: q_text(q, "reference_type"),
        from,
        to,
    }
}

pub async fn list_movements(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let filter = movement_filter(&q);
    let mut query = list_query(&q);
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| movements::page(r, &user, &filter, &query))
        .await?;
    Ok(Json(paged(page)?))
}

pub async fn export_movements(c: Ctx, Query(q): Query<Q>) -> Result<Response> {
    let user = c.user()?;
    let filter = movement_filter(&q);
    let (rows, delimiter, name) = c
        .read(move |r| {
            let rows = movements::all(r, &filter)?;
            Ok((
                rows,
                crate::util::export_delimiter(r),
                format!("stock-movements-{}", stamp(r)),
            ))
        })
        .await?;
    let mut table = Table::new(
        "Stock movements",
        vec![
            Column::new("moved_at", "moved_at"),
            Column::new("sku", "sku"),
            Column::new("item_name", "item_name"),
            Column::new("warehouse_code", "warehouse_code"),
            Column::new("movement_type", "movement_type"),
            Column::new("quantity", "quantity"),
            Column::new("unit_cost", "unit_cost").cost(),
            Column::new("reference_type", "reference_type"),
            Column::new("reference_id", "reference_id"),
            Column::new("reason", "reason"),
            Column::new("moved_by_username", "moved_by_username"),
        ],
    );
    for m in rows {
        table.row(vec![
            m.moved_at.to_string().into(),
            m.stock_item_sku.into(),
            m.stock_item_name.into(),
            m.warehouse_code.into(),
            m.movement_type.into(),
            m.quantity.into(),
            m.unit_cost.into(),
            m.reference_type.into(),
            m.reference_id.into(),
            m.reason.into(),
            m.moved_by_username.into(),
        ]);
    }
    table.download(&user, ExportFormat::Csv, &name, delimiter)
}

fn devalue_cost(
    item: &StockItem,
    method: &str,
    percent: Option<Dec4>,
    fixed: Option<Dec4>,
    when: &str,
) -> std::result::Result<Dec4, String> {
    let base = item.default_cost.unwrap_or(Dec4::ZERO);
    let decimals = currency_decimals(&item.currency_code);
    match method {
        "percent" => {
            let pct =
                percent.ok_or_else(|| format!("Devaluation percent is required when {when}"))?;
            if pct < Dec4::ZERO || pct > Dec4::from_int(100).map_err(|e| e.message)? {
                return Err("Devaluation percent must be between 0 and 100".to_owned());
            }
            let factor = Dec4::from_int(100)
                .map_err(|e| e.message)?
                .sub(pct)
                .map_err(|e| e.message)?;
            base.percent(factor, decimals).map_err(|e| e.message)
        }
        "fixed" => {
            let cost = fixed.ok_or_else(|| format!("New unit cost is required when {when}"))?;
            let cost = cost.round_to(decimals).map_err(|e| e.message)?;
            if cost < Dec4::ZERO {
                return Err("Unit cost cannot be negative".to_owned());
            }
            Ok(cost)
        }
        _ => Err("Invalid devaluation method. Must be 'percent' or 'fixed'".to_owned()),
    }
}

pub async fn create_movement(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let see_costs = user.see_costs();
    let movement_type =
        field_text(&body, "movement_type").unwrap_or_else(|| "adjustment".to_owned());
    let stock_item_id = field_i64(&body, "stock_item_id")?;
    let warehouse_id = field_i64(&body, "warehouse_id")?;
    let quantity = field_dec(&body, "quantity")?;
    let (Some(stock_item_id), Some(warehouse_id), Some(quantity)) =
        (stock_item_id, warehouse_id, quantity)
    else {
        return Err(Error::invalid(
            "stock_item_id, warehouse_id, and quantity are required",
        ));
    };
    let reason = field_text(&body, "reason");
    let notes = field_text(&body, "notes");
    let reference_type = field_text(&body, "reference_type");
    let reference_id = field_i64(&body, "reference_id")?;
    let unit_cost = field_dec(&body, "unit_cost")?;
    let devalue_enabled = field_bool(&body, "devalue_enabled").unwrap_or(false);
    let devalue_method = field_text(&body, "devalue_method")
        .unwrap_or_else(|| "percent".to_owned())
        .to_ascii_lowercase();
    let devalue_percent = field_dec(&body, "devalue_percent")?;
    let devalue_unit_cost = field_dec(&body, "devalue_unit_cost")?;

    let reply = c
        .write(move |tx| {
            let item = items::find(tx, stock_item_id)?
                .ok_or_else(|| Error::not_found("Stock item not found"))?;
            let warehouse_exists: Option<i64> = tx
                .query_row(
                    "SELECT id FROM warehouses WHERE id = ?1",
                    [warehouse_id],
                    |x| x.get(0),
                )
                .optional()?;
            if warehouse_exists.is_none() {
                return Err(Error::invalid("Warehouse not found"));
            }
            let mut lot_type: Option<String> = None;
            let mut unit_cost_override: Option<Dec4> = None;
            let mut consume_from_lot_id: Option<i64> = None;

            if movement_type == "devaluation" {
                if !item.is_trackable {
                    return Err(Error::invalid(
                        "Stock item is not trackable. Devaluation requires trackable items.",
                    ));
                }
                if quantity <= Dec4::ZERO {
                    return Err(Error::invalid("Devaluation quantity must be positive"));
                }
                let base_cost = item.default_cost.unwrap_or(Dec4::ZERO);
                if base_cost <= Dec4::ZERO {
                    return Err(Error::invalid(
                        "Stock item must have a default cost to perform devaluation",
                    ));
                }
                let cost = devalue_cost(
                    &item,
                    &devalue_method,
                    devalue_percent,
                    devalue_unit_cost,
                    "using percent method",
                )
                .map_err(|message| Error::invalid(fix_method_message(message, &devalue_method)))?;
                if cost > base_cost {
                    let text = if see_costs {
                        format!("Devaluation cost ({cost}) cannot be greater than original cost ({base_cost})")
                    } else {
                        format!("Devaluation cost ({cost}) cannot be greater than the original cost.")
                    };
                    return Err(Error::invalid(text));
                }
                let (on_hand, _) = warehouses::row_numbers(tx, warehouse_id, stock_item_id)?;
                if on_hand < quantity {
                    return Err(Error::invalid(format!(
                        "Insufficient stock to devalue. Available: {on_hand}, Requested: {quantity}"
                    )));
                }
                let (movement_id, _) = movements::record_devaluation(
                    tx,
                    stock_item_id,
                    warehouse_id,
                    quantity,
                    user.id,
                    cost,
                    reason.or_else(|| Some("Manual devaluation via API".to_owned())),
                    notes,
                )?;
                let movement = movements::get(tx, movement_id)?;
                tx.log(
                    twb_core::Change::created(
                        "stock_movement",
                        movement_id,
                        format!("devaluation {quantity} of {}", item.sku),
                    )
                    .after(&movement),
                )?;
                tx.event("stock_movement.created", json!({"id": movement_id}))?;
                return Ok(json!({
                    "message": "Stock devaluation recorded successfully",
                    "movement": movement,
                }));
            }

            if movement_type == "return" || movement_type == "waste" {
                if movement_type == "return" && quantity <= Dec4::ZERO {
                    return Err(Error::invalid("Return movements must use a positive quantity"));
                }
                if movement_type == "waste" && quantity >= Dec4::ZERO {
                    return Err(Error::invalid("Waste movements must use a negative quantity"));
                }
                if devalue_enabled {
                    if !item.is_trackable {
                        return Err(Error::invalid(
                            "Stock item is not trackable. Devaluation requires trackable items.",
                        ));
                    }
                    let base_cost = item.default_cost.unwrap_or(Dec4::ZERO);
                    if base_cost <= Dec4::ZERO {
                        return Err(Error::invalid(
                            "Stock item must have a default cost to perform devaluation",
                        ));
                    }
                    let cost = devalue_cost(
                        &item,
                        &devalue_method,
                        devalue_percent,
                        devalue_unit_cost,
                        "devaluation is enabled",
                    )
                    .map_err(|message| Error::invalid(fix_method_message(message, &devalue_method)))?;
                    if cost > base_cost {
                        let text = if see_costs {
                            format!("Devaluation cost ({cost}) cannot be greater than original cost ({base_cost})")
                        } else {
                            format!("Devaluation cost ({cost}) cannot be greater than the original cost.")
                        };
                        return Err(Error::invalid(text));
                    }
                    unit_cost_override = Some(cost);
                    if movement_type == "return" {
                        lot_type = Some("devalued".to_owned());
                    } else {
                        let qty_to_waste = crate::util::abs(quantity)?;
                        let (on_hand, _) =
                            warehouses::row_numbers(tx, warehouse_id, stock_item_id)?;
                        if on_hand < qty_to_waste {
                            return Err(Error::invalid(format!(
                                "Insufficient stock to waste. Available: {on_hand}, Requested: {qty_to_waste}"
                            )));
                        }
                        let (_deval_id, lot_id) = movements::record_devaluation(
                            tx,
                            stock_item_id,
                            warehouse_id,
                            qty_to_waste,
                            user.id,
                            cost,
                            reason
                                .clone()
                                .or_else(|| Some("Devaluation before waste via API".to_owned())),
                            notes.clone(),
                        )?;
                        consume_from_lot_id = Some(lot_id);
                    }
                }
            }

            let mut input = MovementInput::new(
                movement_type.clone(),
                stock_item_id,
                warehouse_id,
                quantity,
                user.id,
            );
            input.reference_type = reference_type;
            input.reference_id = reference_id;
            input.unit_cost = unit_cost_override.or(unit_cost);
            input.reason = reason;
            input.notes = notes;
            input.lot_type = lot_type;
            input.consume_from_lot_id = consume_from_lot_id;
            let (movement_id, updated_stock) = movements::record(tx, input)?;
            let movement = movements::get(tx, movement_id)?;
            tx.log(
                twb_core::Change::created(
                    "stock_movement",
                    movement_id,
                    format!("{} {} of {}", movement.movement_type, movement.quantity, item.sku),
                )
                .after(&movement),
            )?;
            tx.event("stock_movement.created", json!({"id": movement_id}))?;
            let message = if movement_type == "return" && devalue_enabled {
                "Return movement recorded successfully with devaluation applied"
            } else if movement_type == "waste" && devalue_enabled {
                "Waste movement recorded successfully with devaluation applied"
            } else {
                "Stock movement recorded successfully"
            };
            Ok(json!({
                "message": message,
                "movement": movement,
                "updated_stock": updated_stock,
            }))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// The old program wrote "when using percent method" for either method; make it fit the method.
fn fix_method_message(message: String, method: &str) -> String {
    if message.contains("when using percent method") && method == "fixed" {
        message.replace("percent method", "fixed cost method")
    } else {
        message
    }
}

pub async fn create_adjustment(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let stock_item_id = field_i64(&body, "stock_item_id")?;
    let warehouse_id = field_i64(&body, "warehouse_id")?;
    let quantity = field_dec(&body, "quantity")?;
    let (Some(stock_item_id), Some(warehouse_id), Some(quantity)) =
        (stock_item_id, warehouse_id, quantity)
    else {
        let mut error =
            Error::invalid("Missing required fields: stock_item_id, warehouse_id, quantity");
        for name in ["stock_item_id", "warehouse_id", "quantity"] {
            match name {
                "stock_item_id" if stock_item_id.is_none() => {
                    error = error.and_field(name, "Required")
                }
                "warehouse_id" if warehouse_id.is_none() => {
                    error = error.and_field(name, "Required")
                }
                "quantity" if quantity.is_none() => error = error.and_field(name, "Required"),
                _ => {}
            }
        }
        return Err(error);
    };
    let reason = field_text(&body, "reason");
    let notes = field_text(&body, "notes");
    let location = field_text(&body, "location");
    let movement = c
        .write(move |tx| {
            if reservations::require_approval_for_adjustments(tx)?
                && !reservations::user_can_approve_stock_adjustments(&user)
            {
                return Err(forbidden(
                    "You do not have permission to approve stock adjustments.",
                ));
            }
            movements::create_adjustment(
                tx,
                stock_item_id,
                warehouse_id,
                quantity,
                reason,
                notes,
                location,
                user.id,
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Stock adjustment recorded successfully",
            "movement": movement,
        })),
    ))
}

// ---------------------------------------------------------------------------
// Transfers
// ---------------------------------------------------------------------------

pub async fn list_transfers(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    c.user()?;
    let (from, to) = range(
        q_text(&q, "date_from").as_deref(),
        q_text(&q, "date_to").as_deref(),
    );
    let filter = TransferFilter { from, to };
    let page = q_u32(&q, "page").unwrap_or(1).max(1);
    let per_page = q_u32(&q, "per_page").unwrap_or(50).clamp(1, 100);
    let value = c
        .read(move |r| movements::transfer_reply(r, &filter, page, per_page))
        .await?;
    Ok(Json(value))
}

pub async fn get_transfer(c: Ctx, Path(reference_id): Path<i64>) -> Result<Json<Value>> {
    let value = c
        .read(move |r| {
            let (row, pair) = movements::transfer(r, reference_id)?;
            let mut value = serde_json::to_value(&row)?;
            value["movements"] = serde_json::to_value(&pair)?;
            Ok(json!({"transfer": value}))
        })
        .await?;
    Ok(Json(value))
}

pub async fn create_transfer(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let stock_item_id = field_i64(&body, "stock_item_id")?;
    let from_warehouse_id = field_i64(&body, "from_warehouse_id")?;
    let to_warehouse_id = field_i64(&body, "to_warehouse_id")?;
    let quantity_raw = field_dec(&body, "quantity")
        .map_err(|_| Error::invalid("quantity must be a valid number"))?;
    let mut missing = Vec::new();
    if stock_item_id.is_none() {
        missing.push("stock_item_id");
    }
    if from_warehouse_id.is_none() {
        missing.push("from_warehouse_id");
    }
    if to_warehouse_id.is_none() {
        missing.push("to_warehouse_id");
    }
    if quantity_raw.is_none() && !has(&body, "quantity") {
        missing.push("quantity");
    }
    if !missing.is_empty() {
        let mut error = Error::invalid(format!("Missing required fields: {}", missing.join(", ")));
        for name in missing {
            error = error.and_field(name, "Required");
        }
        return Err(error);
    }
    let quantity = quantity_raw.unwrap_or(Dec4::ZERO);
    let notes = field_text(&body, "notes");
    let location = field_text(&body, "location");
    let (reference_id, out_id, in_id) = c
        .write(move |tx| {
            movements::create_transfer(
                tx,
                stock_item_id.unwrap_or(0),
                from_warehouse_id.unwrap_or(0),
                to_warehouse_id.unwrap_or(0),
                quantity,
                user.id,
                notes,
                location,
            )
        })
        .await?;
    let reply = c
        .read(move |r| {
            Ok(json!({
                "message": "Stock transfer completed successfully",
                "reference_id": reference_id,
                "transfers": [
                    {"movement_id": out_id, "movement": movements::get(r, out_id)?},
                    {"movement_id": in_id, "movement": movements::get(r, in_id)?},
                ],
            }))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

// ---------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------

pub async fn valuation_report(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let warehouse_id = q_i64(&q, "warehouse_id");
    let category = q_text(&q, "category");
    let currency = q_text(&q, "currency_code");
    let report = c
        .read(move |r| {
            reports::valuation(r, warehouse_id, category.as_deref(), currency.as_deref())
        })
        .await?;
    let mut value = serde_json::to_value(&report)?;
    hide_key(&mut value, "value", user.see_costs());
    Ok(Json(value))
}

pub async fn export_valuation(c: Ctx, Query(q): Query<Q>) -> Result<Response> {
    let user = c.user()?;
    let warehouse_id = q_i64(&q, "warehouse_id");
    let category = q_text(&q, "category");
    let currency = q_text(&q, "currency_code");
    let (report, delimiter, name) = c
        .read(move |r| {
            let report =
                reports::valuation(r, warehouse_id, category.as_deref(), currency.as_deref())?;
            Ok((
                report,
                crate::util::export_delimiter(r),
                format!("stock-valuation-{}", stamp(r)),
            ))
        })
        .await?;
    let mut table = Table::new(
        "Stock valuation",
        vec![
            Column::new("warehouse_code", "warehouse_code"),
            Column::new("warehouse_name", "warehouse_name"),
            Column::new("sku", "sku"),
            Column::new("item_name", "item_name"),
            Column::new("category", "category"),
            Column::new("quantity", "quantity"),
            Column::new("unit_cost", "unit_cost").cost(),
            Column::new("total_value", "total_value").cost(),
            Column::new("currency_code", "currency_code"),
        ],
    );
    for item in report.item_details {
        let code = item.currency.clone();
        table.row(vec![
            item.warehouse_code.into(),
            item.warehouse_name.into(),
            item.sku.into(),
            item.name.into(),
            item.category.into(),
            item.quantity.into(),
            item.cost.into(),
            item.value.into(),
            code.into(),
        ]);
    }
    table.download(&user, ExportFormat::Csv, &name, delimiter)
}

pub async fn movement_history_report(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let filter = movement_filter(&q);
    let page = q_u32(&q, "page");
    let per_page = q_u32(&q, "per_page");
    let report = c
        .read(move |r| reports::movement_history(r, &user, &filter, page, per_page))
        .await?;
    Ok(Json(serde_json::to_value(&report)?))
}

pub async fn turnover_report(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let (start, end) = range(
        q_text(&q, "start_date").as_deref(),
        q_text(&q, "end_date").as_deref(),
    );
    let item_id = q_i64(&q, "item_id");
    let report = c
        .read(move |r| {
            let now = r.now();
            let end = end.unwrap_or(now);
            let start = start.unwrap_or_else(|| end.add_seconds(-365 * 86_400));
            reports::turnover(r, Some(start), Some(end), item_id)
        })
        .await?;
    Ok(Json(serde_json::to_value(&report)?))
}

pub async fn low_stock_report(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let warehouse_id = q_i64(&q, "warehouse_id");
    let report = c.read(move |r| reports::low_stock(r, warehouse_id)).await?;
    Ok(Json(serde_json::to_value(&report)?))
}

pub async fn low_stock_alerts(c: Ctx) -> Result<Json<Value>> {
    let report = c.read(|r| reports::low_stock(r, None)).await?;
    Ok(Json(serde_json::to_value(&report)?))
}

pub async fn dashboard(c: Ctx) -> Result<Json<Value>> {
    let report = c.read(reports::dashboard).await?;
    Ok(Json(serde_json::to_value(&report)?))
}

// ---------------------------------------------------------------------------
// Suppliers
// ---------------------------------------------------------------------------

pub async fn list_suppliers(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let search = q_text(&q, "search").or_else(|| q_text(&q, "q"));
    let active_only = if let Some(flag) = query_flag(&q, "active") {
        flag
    } else {
        query_flag(&q, "active_only").unwrap_or(true)
    };
    let mut query = list_query(&q);
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| suppliers::page(r, &user, search.as_deref(), active_only, &query))
        .await?;
    Ok(Json(paged(page)?))
}

pub async fn get_supplier(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let supplier = c.read(move |r| suppliers::get(r, id)).await?;
    Ok(Json(json!({"supplier": supplier})))
}

pub async fn create_supplier(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let mut missing = Vec::new();
    if field_text(&body, "code").is_none() {
        missing.push("code");
    }
    if field_text(&body, "name").is_none() {
        missing.push("name");
    }
    if !missing.is_empty() {
        return Err(Error::invalid(format!(
            "Missing required fields: {}",
            missing.join(", ")
        )));
    }
    let new = NewSupplier {
        code: field_text(&body, "code").unwrap_or_default(),
        name: field_text(&body, "name").unwrap_or_default(),
        description: field_text(&body, "description"),
        contact_person: field_text(&body, "contact_person"),
        email: field_text(&body, "email"),
        phone: field_text(&body, "phone"),
        address: field_text(&body, "address"),
        website: field_text(&body, "website"),
        tax_id: field_text(&body, "tax_id"),
        payment_terms: field_text(&body, "payment_terms"),
        currency_code: field_text(&body, "currency_code").unwrap_or_else(|| "EUR".to_owned()),
        is_active: field_bool(&body, "is_active").unwrap_or(true),
        notes: field_text(&body, "notes"),
    };
    let supplier = c.write(move |tx| suppliers::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Supplier created successfully", "supplier": supplier})),
    ))
}

pub async fn update_supplier(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let edit = SupplierEdit {
        code: field_text(&body, "code"),
        name: field_text(&body, "name"),
        description: field_change(&body, "description"),
        contact_person: field_change(&body, "contact_person"),
        email: field_change(&body, "email"),
        phone: field_change(&body, "phone"),
        address: field_change(&body, "address"),
        website: field_change(&body, "website"),
        tax_id: field_change(&body, "tax_id"),
        payment_terms: field_change(&body, "payment_terms"),
        currency_code: field_text(&body, "currency_code"),
        is_active: field_bool(&body, "is_active"),
        notes: field_change(&body, "notes"),
    };
    let supplier = c.write(move |tx| suppliers::update(tx, id, edit)).await?;
    Ok(Json(
        json!({"message": "Supplier updated successfully", "supplier": supplier}),
    ))
}

pub async fn delete_supplier(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    c.write(move |tx| suppliers::deactivate(tx, id)).await?;
    Ok(Json(
        json!({"message": "Supplier deactivated successfully"}),
    ))
}

pub async fn supplier_stock_items(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let items = c
        .read(move |r| {
            suppliers::get(r, id)?;
            suppliers::links_of_supplier(r, id)
        })
        .await?;
    Ok(Json(json!({"items": items})))
}

// ---------------------------------------------------------------------------
// Purchase orders
// ---------------------------------------------------------------------------

fn parse_lines(body: &Value) -> Result<Vec<NewLine>> {
    let Some(list) = field(body, "items") else {
        return Ok(Vec::new());
    };
    if list.is_null() {
        return Ok(Vec::new());
    }
    let list = list
        .as_array()
        .ok_or_else(|| Error::invalid("Invalid purchase order payload"))?;
    let mut lines = Vec::new();
    for entry in list {
        let description = field_text(entry, "description").unwrap_or_default();
        if description.is_empty() {
            return Err(Error::invalid("Each item requires a non-empty description"));
        }
        let quantity_ordered = match field(entry, "quantity_ordered") {
            None | Some(Value::Null) => Dec4::from_int(1)?,
            Some(Value::String(s)) if s.trim().is_empty() => Dec4::from_int(1)?,
            Some(value) => crate::util::parse_dec(Some(value), "quantity_ordered")
                .map_err(|_| Error::invalid("Invalid item quantity or unit cost"))?
                .unwrap_or(Dec4::from_int(1)?),
        };
        let unit_cost = match field(entry, "unit_cost") {
            None | Some(Value::Null) => Dec4::ZERO,
            Some(Value::String(s)) if s.trim().is_empty() => Dec4::ZERO,
            Some(value) => crate::util::parse_dec(Some(value), "unit_cost")
                .map_err(|_| Error::invalid("Invalid item quantity or unit cost"))?
                .unwrap_or(Dec4::ZERO),
        };
        if quantity_ordered <= Dec4::ZERO {
            return Err(Error::invalid("quantity_ordered must be greater than zero"));
        }
        if unit_cost < Dec4::ZERO {
            return Err(Error::invalid("unit_cost must be zero or greater"));
        }
        lines.push(NewLine {
            id: field_i64(entry, "id")
                .map_err(|_| Error::invalid("Invalid purchase order payload"))?,
            stock_item_id: field_i64(entry, "stock_item_id")
                .map_err(|_| Error::invalid("Invalid purchase order payload"))?,
            supplier_stock_item_id: field_i64(entry, "supplier_stock_item_id")
                .map_err(|_| Error::invalid("Invalid purchase order payload"))?,
            description,
            supplier_sku: field_text(entry, "supplier_sku"),
            quantity_ordered,
            unit_cost,
            warehouse_id: field_i64(entry, "warehouse_id")
                .map_err(|_| Error::invalid("Invalid purchase order payload"))?,
            notes: field_text(entry, "notes"),
        });
    }
    Ok(lines)
}

fn date_opt(body: &Value, key: &str) -> Result<Option<Date>> {
    match field_text(body, key) {
        None => Ok(None),
        Some(text) => crate::util::date_field(&text, key).map(Some),
    }
}

pub async fn list_purchase_orders(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let see_costs = user.see_costs();
    let status = q_text(&q, "status");
    let supplier_id = q_i64(&q, "supplier_id");
    let mut query = list_query(&q);
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .read(move |r| purchase::page(r, &user, status.as_deref(), supplier_id, &query))
        .await?;
    let mut value = paged(page)?;
    hide_order_costs(&mut value, see_costs);
    Ok(Json(value))
}

pub async fn export_purchase_orders(c: Ctx, Query(q): Query<Q>) -> Result<Response> {
    let user = c.user()?;
    let status = q_text(&q, "status");
    let supplier_id = q_i64(&q, "supplier_id");
    let (orders, delimiter, name) = c
        .read(move |r| {
            let orders = purchase::all(r, status.as_deref(), supplier_id)?;
            Ok((
                orders,
                crate::util::export_delimiter(r),
                format!("purchase-orders-{}", stamp(r)),
            ))
        })
        .await?;
    let mut table = Table::new(
        "Purchase orders",
        vec![
            Column::new("po_number", "po_number"),
            Column::new("supplier_code", "supplier_code"),
            Column::new("supplier_name", "supplier_name"),
            Column::new("order_date", "order_date"),
            Column::new("expected_delivery_date", "expected_delivery_date"),
            Column::new("status", "status"),
            Column::new("currency_code", "currency_code"),
            Column::new("subtotal", "subtotal").cost(),
            Column::new("tax_amount", "tax_amount").cost(),
            Column::new("shipping_cost", "shipping_cost").cost(),
            Column::new("total_amount", "total_amount").cost(),
        ],
    );
    for order in orders {
        table.row(vec![
            order.po_number.into(),
            order.supplier_code.into(),
            order.supplier_name.into(),
            order.order_date.into(),
            order.expected_delivery_date.into(),
            order.status.into(),
            order.currency_code.into(),
            order.subtotal.into(),
            order.tax_amount.into(),
            order.shipping_cost.into(),
            order.total_amount.into(),
        ]);
    }
    table.download(&user, ExportFormat::Csv, &name, delimiter)
}

pub async fn get_purchase_order(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let see_costs = c.user()?.see_costs();
    let order = c.read(move |r| purchase::get(r, id)).await?;
    let mut value = json!({"purchase_order": order});
    hide_order_costs(&mut value, see_costs);
    Ok(Json(value))
}

pub async fn create_purchase_order(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let see_costs = user.see_costs();
    let supplier_id = field_i64(&body, "supplier_id")?;
    let Some(supplier_id) = supplier_id else {
        return Err(Error::invalid("supplier_id is required"));
    };
    let items = parse_lines(&body)?;
    let order_date = match date_opt(&body, "order_date")? {
        Some(date) => date,
        None => c.read(|r| r.today()).await?,
    };
    let expected_delivery_date = date_opt(&body, "expected_delivery_date")?;
    let project_id = field_i64(&body, "project_id")?;
    let new = NewOrder {
        supplier_id,
        project_id,
        order_date,
        expected_delivery_date,
        notes: field_text(&body, "notes"),
        internal_notes: field_text(&body, "internal_notes"),
        currency_code: field_text(&body, "currency_code").unwrap_or_else(|| "EUR".to_owned()),
        items,
    };
    let order = c.write(move |tx| purchase::create(tx, &user, new)).await?;
    let mut value = json!({
        "message": "Purchase order created successfully",
        "purchase_order": order,
    });
    hide_order_costs(&mut value, see_costs);
    Ok((StatusCode::CREATED, Json(value)))
}

pub async fn update_purchase_order(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let see_costs = user.see_costs();
    let mut edit = OrderEdit {
        order_date: date_opt(&body, "order_date")?,
        expected_delivery_date: if has(&body, "expected_delivery_date") {
            Some(date_opt(&body, "expected_delivery_date")?)
        } else {
            None
        },
        notes: field_change(&body, "notes"),
        internal_notes: field_change(&body, "internal_notes"),
        currency_code: field_text(&body, "currency_code"),
        project_id: if has(&body, "project_id") {
            Some(field_i64(&body, "project_id")?)
        } else {
            None
        },
        items: if has(&body, "items") {
            Some(parse_lines(&body)?)
        } else {
            None
        },
    };
    // A hidden cost comes back as null, an empty text or "0": keep the stored cost of the line,
    // matched by its id (the lines may be reordered or changed).
    let hidden_costs: Option<Vec<bool>> = if !user.see_costs() {
        field(&body, "items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| match field(item, "unit_cost") {
                        None | Some(Value::Null) => true,
                        Some(Value::String(s)) => {
                            let text = s.trim();
                            text.is_empty()
                                || Dec4::parse(text).map(|v| v.is_zero()).unwrap_or(false)
                        }
                        Some(Value::Number(n)) => Dec4::parse(&n.to_string())
                            .map(|v| v.is_zero())
                            .unwrap_or(false),
                        Some(_) => false,
                    })
                    .collect()
            })
    } else {
        None
    };
    let order = c
        .write(move |tx| {
            if let (Some(flags), Some(lines)) = (hidden_costs, edit.items.as_mut()) {
                let old = purchase::get(tx, id)?;
                for (line, hidden) in lines.iter_mut().zip(flags) {
                    if !hidden {
                        continue;
                    }
                    match line.id {
                        Some(line_id) => {
                            let old_line =
                                old.items.iter().find(|o| o.id == line_id).ok_or_else(|| {
                                    Error::field("items", "Purchase order line not found.")
                                })?;
                            line.unit_cost = old_line.unit_cost;
                        }
                        None => line.unit_cost = Dec4::ZERO,
                    }
                }
            }
            purchase::update(tx, id, edit)
        })
        .await?;
    let mut value = json!({
        "message": "Purchase order updated successfully",
        "purchase_order": order,
    });
    hide_order_costs(&mut value, see_costs);
    Ok(Json(value))
}

pub async fn delete_purchase_order(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    c.write(move |tx| purchase::delete(tx, id)).await?;
    Ok(Json(
        json!({"message": "Purchase order deleted successfully"}),
    ))
}

pub async fn send_purchase_order(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let see_costs = c.user()?.see_costs();
    let order = c.write(move |tx| purchase::send(tx, id)).await?;
    let mut value = json!({
        "message": "Purchase order marked as sent",
        "purchase_order": order,
    });
    hide_order_costs(&mut value, see_costs);
    Ok(Json(value))
}

pub async fn cancel_purchase_order(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let see_costs = c.user()?.see_costs();
    let order = c.write(move |tx| purchase::cancel(tx, id)).await?;
    let mut value = json!({
        "message": "Purchase order cancelled",
        "purchase_order": order,
    });
    hide_order_costs(&mut value, see_costs);
    Ok(Json(value))
}

pub async fn receive_purchase_order(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let see_costs = user.see_costs();
    let warehouse_id = field_i64(&body, "warehouse_id")?;
    let received_date = date_opt(&body, "received_date")?;
    let mut lines = Vec::new();
    if let Some(items) = field(&body, "items").and_then(Value::as_array) {
        for entry in items {
            let Some(item_id) = field_i64(entry, "item_id")? else {
                continue;
            };
            lines.push(ReceiveLine {
                item_id,
                quantity_received: field_dec(entry, "quantity_received")?,
                warehouse_id: field_i64(entry, "warehouse_id")?,
            });
        }
    }
    let order = c
        .write(move |tx| {
            purchase::receive(tx, id, warehouse_id, &lines, received_date, Some(user.id))
        })
        .await?;
    let mut value = json!({
        "message": "Purchase order received successfully",
        "purchase_order": order,
    });
    hide_order_costs(&mut value, see_costs);
    Ok(Json(value))
}

pub async fn purchase_order_pdf(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let (bytes, name) = c
        .write(move |tx| {
            let order = purchase::get(tx, id)?;
            let bytes = pdf::purchase_order_pdf(tx, &order)?;
            let name = format!("{}.pdf", order.po_number.replace('/', "-"));
            Ok((bytes, name))
        })
        .await?;
    files::download(bytes, &name)
}

pub async fn email_purchase_order(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let see_costs = c.user()?.see_costs();
    let recipient_override = field_text(&body, "recipient");
    let recipient = c
        .write(move |tx| {
            let order = purchase::get(tx, id)?;
            let supplier_email = suppliers::find(tx, order.supplier_id)?
                .and_then(|s| s.email)
                .map(|e| e.trim().to_owned())
                .filter(|e| !e.is_empty());
            let recipient = recipient_override
                .clone()
                .or_else(|| supplier_email.clone())
                .unwrap_or_default();
            if recipient.is_empty() {
                return Err(Error::invalid(
                    "Supplier has no email address; provide recipient in the request body",
                ));
            }
            if !see_costs
                && !supplier_email.as_deref().is_some_and(|saved| {
                    saved.trim().to_lowercase() == recipient.trim().to_lowercase()
                })
            {
                return Err(forbidden(
                    "You may not see costs, so a purchase order can only be emailed to the supplier's saved address.",
                ));
            }
            let pdf_bytes = pdf::purchase_order_pdf(tx, &order)?;
            let filename = format!("{}.pdf", order.po_number.replace('/', "-"));
            let subject = format!("Purchase Order {}", order.po_number);
            let text = format!("Please find attached purchase order {}.", order.po_number);
            let mail = twb_core::Mail {
                to: vec![recipient.clone()],
                cc: Vec::new(),
                bcc: Vec::new(),
                reply_to: None,
                subject,
                text: text.clone(),
                html: Some(format!("<p>{}</p>", escape_html(&text))),
                attachments: vec![twb_core::mail::Attachment {
                    filename,
                    mime: "application/pdf".to_owned(),
                    bytes: pdf_bytes,
                }],
            };
            tx.mail(&mail)?;
            Ok(recipient)
        })
        .await?;
    Ok(Json(json!({
        "message": "Purchase order emailed successfully",
        "recipient": recipient,
    })))
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ---------------------------------------------------------------------------
// Reservations
// ---------------------------------------------------------------------------

pub async fn list_reservations(c: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = match q.get("status") {
        None => Some("reserved".to_owned()),
        Some(s) if s.trim() == "all" || s.trim().is_empty() => None,
        Some(s) => Some(s.trim().to_owned()),
    };
    let filter = ReservationFilter {
        status,
        reservation_type: q_text(&q, "reservation_type"),
        stock_item_id: q_i64(&q, "stock_item_id"),
        warehouse_id: q_i64(&q, "warehouse_id"),
    };
    let mut query = list_query(&q);
    if query.per_page.is_none() {
        query.per_page = Some(50);
    }
    let page = c
        .write(move |tx| {
            reservations::expire_overdue(tx)?;
            reservations::page(tx, &user, &filter, &query)
        })
        .await?;
    Ok(Json(paged(page)?))
}

pub async fn get_reservation(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let reservation = c.read(move |r| reservations::get(r, id)).await?;
    Ok(Json(json!({"reservation": reservation})))
}

pub async fn fulfill_reservation(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let result = c.write(move |tx| reservations::fulfill(tx, id)).await;
    match result {
        Ok(reservation) => Ok(Json(json!({
            "message": "Reservation fulfilled",
            "reservation": reservation,
        }))),
        Err(e) if e.status == StatusCode::BAD_REQUEST => Err(Error::invalid(
            "Reservation cannot be fulfilled in its current state",
        )),
        Err(e) => Err(e),
    }
}

pub async fn cancel_reservation(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let result = c.write(move |tx| reservations::cancel(tx, id)).await;
    match result {
        Ok(reservation) => Ok(Json(json!({
            "message": "Reservation cancelled",
            "reservation": reservation,
        }))),
        Err(e) if e.status == StatusCode::BAD_REQUEST => Err(Error::invalid(
            "Reservation cannot be cancelled in its current state",
        )),
        Err(e) => Err(e),
    }
}

/// The hourly job that expires reservations past their date.
pub async fn expire_job(app: twb_core::App) -> Result<()> {
    app.write(|tx| {
        reservations::expire_overdue(tx)?;
        Ok(())
    })
    .await
}
