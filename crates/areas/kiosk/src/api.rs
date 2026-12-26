//! The doors of the kiosk. Old doors of `app/routes/kiosk.py` keep their paths
//! (`/api/kiosk/...`); a small status door for the new screen is added under `/api/v1/kiosk/`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Ctx, Dec4, Error, Instant, Json, Reader, Result, Tx, User};

// ---------------------------------------------------------------------------
// Reading the body
// ---------------------------------------------------------------------------

fn text_field(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(|v| match v {
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn int_field(body: &Value, key: &str) -> Option<i64> {
    body.get(key).and_then(|v| match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    })
}

fn dec_field(body: &Value, key: &str) -> Option<Dec4> {
    match body.get(key) {
        Some(Value::Number(n)) => Dec4::parse(&n.to_string()).ok(),
        Some(Value::String(s)) => Dec4::parse(s).ok(),
        _ => None,
    }
}

fn bad(message: impl Into<String>) -> Error {
    Error::new(StatusCode::BAD_REQUEST, "validation_error", message)
}

fn not_found(message: impl Into<String>) -> Error {
    Error::new(StatusCode::NOT_FOUND, "not_found", message)
}

/// The old `@module_enabled("workday")` of the kiosk workday doors.
fn require_workday(r: &Reader, user: &User) -> Result<()> {
    let disabled: String = r.setting("disabled_module_ids").unwrap_or_default();
    let disabled: BTreeSet<String> = serde_json::from_str(&disabled).unwrap_or_default();
    let who = twb_core::modules::Who {
        is_admin: user.is_admin,
        is_super_admin: user.is_super_admin,
        hidden_by_role: &user.hidden_modules_by_role,
    };
    if !twb_core::modules::is_enabled("workday", &disabled, &who) {
        let name = twb_core::modules::module("workday").map_or("workday", |m| m.name);
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "module_disabled",
            format!("Module '{name}' is disabled."),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Settings and lists
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
pub struct KioskSettings {
    pub kiosk_allow_camera_scanning: bool,
    pub kiosk_auto_logout_minutes: i64,
}

pub async fn settings(c: Ctx) -> Result<Json<KioskSettings>> {
    let settings = c
        .read(|r| {
            Ok(KioskSettings {
                kiosk_allow_camera_scanning: r
                    .setting("kiosk_allow_camera_scanning")
                    .unwrap_or(true),
                kiosk_auto_logout_minutes: r.setting("kiosk_auto_logout_minutes").unwrap_or(15),
            })
        })
        .await?;
    Ok(Json(settings))
}

/// What the kiosk screen needs to know before it shows the interface.
#[derive(Debug, Serialize, TS)]
pub struct KioskStatus {
    pub enabled: bool,
    pub allow_camera_scanning: bool,
    pub auto_logout_minutes: i64,
}

pub async fn kiosk_status(c: Ctx) -> Result<Json<KioskStatus>> {
    let status = c
        .read(|r| {
            Ok(KioskStatus {
                enabled: r.setting("kiosk_mode_enabled").unwrap_or(false),
                allow_camera_scanning: r.setting("kiosk_allow_camera_scanning").unwrap_or(true),
                auto_logout_minutes: r.setting("kiosk_auto_logout_minutes").unwrap_or(15),
            })
        })
        .await?;
    Ok(Json(status))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WarehouseChoice {
    pub id: i64,
    pub name: String,
    pub code: String,
}

#[derive(Debug, Serialize, TS)]
pub struct WarehouseList {
    pub warehouses: Vec<WarehouseChoice>,
}

pub async fn warehouses(c: Ctx) -> Result<Json<WarehouseList>> {
    let warehouses = c
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id, name, code FROM warehouses WHERE is_active = 1 ORDER BY code",
            )?;
            let rows = q.query_map([], |x| {
                Ok(WarehouseChoice {
                    id: x.get(0)?,
                    name: x.get(1)?,
                    code: x.get(2)?,
                })
            })?;
            Ok(WarehouseList {
                warehouses: rows.collect::<twb_core::rusqlite::Result<_>>()?,
            })
        })
        .await?;
    Ok(Json(warehouses))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectChoice {
    pub id: i64,
    pub name: String,
    pub client_name: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct ProjectList {
    pub projects: Vec<ProjectChoice>,
}

pub async fn projects(c: Ctx) -> Result<Json<ProjectList>> {
    let projects = c
        .read(|r| {
            let mut q = r.prepare(
                "SELECT p.id, p.name, c.name FROM projects p LEFT JOIN clients c ON c.id = p.client_id
                 WHERE p.status = 'active' ORDER BY p.name COLLATE NOCASE",
            )?;
            let rows = q.query_map([], |x| {
                Ok(ProjectChoice {
                    id: x.get(0)?,
                    name: x.get(1)?,
                    client_name: x.get(2)?,
                })
            })?;
            Ok(ProjectList {
                projects: rows.collect::<twb_core::rusqlite::Result<_>>()?,
            })
        })
        .await?;
    Ok(Json(projects))
}

// ---------------------------------------------------------------------------
// Barcode lookup and stock
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct KioskItem {
    pub id: i64,
    pub sku: String,
    pub name: String,
    pub barcode: Option<String>,
    pub unit: String,
    pub description: Option<String>,
    pub category: Option<String>,
    pub image_url: Option<String>,
    pub is_trackable: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct StockLevel {
    pub warehouse_id: i64,
    pub warehouse_name: String,
    pub warehouse_code: String,
    pub quantity_on_hand: Dec4,
    pub quantity_available: Dec4,
    pub quantity_reserved: Dec4,
    pub location: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct BarcodeReply {
    pub item: KioskItem,
    pub stock_levels: Vec<StockLevel>,
}

pub async fn barcode_lookup(c: Ctx, Json(body): Json<Value>) -> Result<Json<BarcodeReply>> {
    let Some(barcode) = text_field(&body, "barcode") else {
        return Err(bad("Barcode required"));
    };
    let reply = c
        .read(move |r| {
            let columns = "id, sku, name, barcode, unit, description, category, image_url, is_trackable";
            let read_item = |row: &twb_core::rusqlite::Row| -> twb_core::rusqlite::Result<KioskItem> {
                Ok(KioskItem {
                    id: row.get(0)?,
                    sku: row.get(1)?,
                    name: row.get(2)?,
                    barcode: row.get(3)?,
                    unit: row.get(4)?,
                    description: row.get(5)?,
                    category: row.get(6)?,
                    image_url: row.get(7)?,
                    is_trackable: row.get(8)?,
                })
            };
            let item: Option<KioskItem> = r
                .query_row(
                    &format!(
                        "SELECT {columns} FROM stock_items WHERE barcode = ?1 AND is_active = 1 ORDER BY id LIMIT 1"
                    ),
                    [&barcode],
                    read_item,
                )
                .optional()?;
            let item = match item {
                Some(item) => item,
                None => r
                    .query_row(
                        &format!(
                            "SELECT {columns} FROM stock_items WHERE twb_lower(sku) = twb_lower(?1) AND is_active = 1 ORDER BY id LIMIT 1"
                        ),
                        [&barcode],
                        read_item,
                    )
                    .optional()?
                    .ok_or_else(|| not_found("Item not found"))?,
            };
            let mut q = r.prepare(
                "SELECT ws.warehouse_id, w.name, w.code, ws.quantity_on_hand, ws.quantity_reserved, ws.location
                 FROM warehouse_stock ws JOIN warehouses w ON w.id = ws.warehouse_id
                 WHERE ws.stock_item_id = ?1 AND w.is_active = 1 ORDER BY w.id",
            )?;
            let rows = q.query_map([item.id], |x| {
                let on_hand: Dec4 = x.get(3)?;
                let reserved: Dec4 = x.get(4)?;
                Ok(StockLevel {
                    warehouse_id: x.get(0)?,
                    warehouse_name: x.get(1)?,
                    warehouse_code: x.get(2)?,
                    quantity_on_hand: on_hand,
                    quantity_available: Dec4::from_raw(on_hand.raw().saturating_sub(reserved.raw())),
                    quantity_reserved: reserved,
                    location: x.get(5)?,
                })
            })?;
            let stock_levels: Vec<StockLevel> = rows
                .collect::<std::result::Result<Vec<_>, twb_core::rusqlite::Error>>()
                .map_err(Error::internal)?;
            Ok(BarcodeReply {
                item,
                stock_levels,
            })
        })
        .await?;
    Ok(Json(reply))
}

fn ensure_warehouse_stock(tx: &Tx, warehouse_id: i64, stock_item_id: i64) -> Result<()> {
    let found: Option<i64> = tx
        .query_row(
            "SELECT id FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
            params![warehouse_id, stock_item_id],
            |x| x.get(0),
        )
        .optional()?;
    if found.is_none() {
        let now = tx.now();
        tx.execute(
            "INSERT INTO warehouse_stock (warehouse_id, stock_item_id, quantity_on_hand, quantity_reserved,
                 created_at, updated_at) VALUES (?1, ?2, 0, 0, ?3, ?3)",
            params![warehouse_id, stock_item_id, now],
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_movement(
    tx: &Tx,
    movement_type: &str,
    stock_item_id: i64,
    warehouse_id: i64,
    quantity: Dec4,
    moved_by: i64,
    reference_type: Option<&str>,
    reference_id: Option<i64>,
    reason: Option<&str>,
    notes: Option<&str>,
) -> Result<(i64, Dec4)> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO stock_movements (movement_type, stock_item_id, warehouse_id, quantity,
             reference_type, reference_id, unit_cost, reason, notes, moved_by, moved_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?9, ?10)",
        params![
            movement_type,
            stock_item_id,
            warehouse_id,
            quantity,
            reference_type,
            reference_id,
            reason,
            notes,
            moved_by,
            now
        ],
    )?;
    let movement_id = tx.last_insert_rowid();
    ensure_warehouse_stock(tx, warehouse_id, stock_item_id)?;
    tx.execute(
        "UPDATE warehouse_stock SET quantity_on_hand = quantity_on_hand + ?1, updated_at = ?2
         WHERE warehouse_id = ?3 AND stock_item_id = ?4",
        params![quantity, now, warehouse_id, stock_item_id],
    )?;
    let new_quantity: Dec4 = tx.query_row(
        "SELECT quantity_on_hand FROM warehouse_stock WHERE warehouse_id = ?1 AND stock_item_id = ?2",
        params![warehouse_id, stock_item_id],
        |x| x.get(0),
    )?;
    Ok((movement_id, new_quantity))
}

#[derive(Debug, Serialize, TS)]
pub struct AdjustReply {
    pub success: bool,
    pub movement_id: i64,
    pub new_quantity: Dec4,
    pub message: String,
}

pub async fn adjust_stock(c: Ctx, Json(body): Json<Value>) -> Result<Json<AdjustReply>> {
    let user = c.user()?;
    let Some(stock_item_id) = int_field(&body, "stock_item_id").filter(|id| *id != 0) else {
        return Err(bad("Item and warehouse required"));
    };
    let Some(warehouse_id) = int_field(&body, "warehouse_id").filter(|id| *id != 0) else {
        return Err(bad("Item and warehouse required"));
    };
    let Some(quantity) = dec_field(&body, "quantity") else {
        return Err(bad("This request could not be read"));
    };
    if quantity == Dec4::ZERO {
        return Err(bad("Quantity cannot be zero"));
    }
    let too_large = Dec4::from_int(1_000_000)?;
    if quantity > too_large || quantity < too_large.neg()? {
        return Err(bad(
            "Quantity is too large. Please contact an administrator.",
        ));
    }
    let reason = text_field(&body, "reason").unwrap_or_else(|| "Kiosk adjustment".to_owned());
    let notes = text_field(&body, "notes");
    let moved_by = user.id;
    let reply = c
        .write(move |tx| {
            let item_active: Option<bool> = tx
                .query_row(
                    "SELECT is_active FROM stock_items WHERE id = ?1",
                    [stock_item_id],
                    |x| x.get(0),
                )
                .optional()?;
            if item_active != Some(true) {
                return Err(not_found("Item not found or inactive"));
            }
            let warehouse_active: Option<bool> = tx
                .query_row(
                    "SELECT is_active FROM warehouses WHERE id = ?1",
                    [warehouse_id],
                    |x| x.get(0),
                )
                .optional()?;
            if warehouse_active != Some(true) {
                return Err(not_found("Warehouse not found or inactive"));
            }
            let (movement_id, new_quantity) = record_movement(
                tx,
                "adjustment",
                stock_item_id,
                warehouse_id,
                quantity,
                moved_by,
                None,
                None,
                Some(&reason),
                notes.as_deref(),
            )?;
            tx.log(
                twb_core::Change::created("stock_movement", movement_id, "Kiosk stock adjustment")
                    .after(&json!({
                        "movement_type": "adjustment",
                        "stock_item_id": stock_item_id,
                        "warehouse_id": warehouse_id,
                        "quantity": quantity,
                    })),
            )?;
            tx.event(
                "stock_movement.kiosk_adjustment",
                json!({
                    "id": movement_id,
                    "movement_id": movement_id,
                    "stock_item_id": stock_item_id,
                    "warehouse_id": warehouse_id,
                    "quantity": quantity,
                }),
            )?;
            Ok(AdjustReply {
                success: true,
                movement_id,
                new_quantity,
                message: "Stock adjustment recorded successfully".to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct TransferReply {
    pub success: bool,
    pub from_quantity: Dec4,
    pub to_quantity: Dec4,
    pub message: String,
}

pub async fn transfer_stock(c: Ctx, Json(body): Json<Value>) -> Result<Json<TransferReply>> {
    let user = c.user()?;
    let (Some(stock_item_id), Some(from_warehouse_id), Some(to_warehouse_id)) = (
        int_field(&body, "stock_item_id").filter(|id| *id != 0),
        int_field(&body, "from_warehouse_id").filter(|id| *id != 0),
        int_field(&body, "to_warehouse_id").filter(|id| *id != 0),
    ) else {
        return Err(bad(
            "Item, source warehouse, and destination warehouse required",
        ));
    };
    if from_warehouse_id == to_warehouse_id {
        return Err(bad("Source and destination warehouses must be different"));
    }
    let Some(quantity) = dec_field(&body, "quantity") else {
        return Err(bad("Quantity must be positive"));
    };
    if quantity <= Dec4::ZERO {
        return Err(bad("Quantity must be positive"));
    }
    if quantity > Dec4::from_int(1_000_000)? {
        return Err(bad(
            "Quantity is too large. Please contact an administrator.",
        ));
    }
    let notes = text_field(&body, "notes");
    let moved_by = user.id;
    let reply = c
        .write(move |tx| {
            let item_active: Option<bool> = tx
                .query_row(
                    "SELECT is_active FROM stock_items WHERE id = ?1",
                    [stock_item_id],
                    |x| x.get(0),
                )
                .optional()?;
            if item_active != Some(true) {
                return Err(not_found("Item not found or inactive"));
            }
            let from_active: Option<bool> = tx
                .query_row(
                    "SELECT is_active FROM warehouses WHERE id = ?1",
                    [from_warehouse_id],
                    |x| x.get(0),
                )
                .optional()?;
            if from_active != Some(true) {
                return Err(not_found("Source warehouse not found or inactive"));
            }
            let to_active: Option<bool> = tx
                .query_row(
                    "SELECT is_active FROM warehouses WHERE id = ?1",
                    [to_warehouse_id],
                    |x| x.get(0),
                )
                .optional()?;
            if to_active != Some(true) {
                return Err(not_found("Destination warehouse not found or inactive"));
            }
            let from_stock: Option<(Dec4, Dec4)> = tx
                .query_row(
                    "SELECT quantity_on_hand, quantity_reserved FROM warehouse_stock
                     WHERE warehouse_id = ?1 AND stock_item_id = ?2",
                    params![from_warehouse_id, stock_item_id],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
            let available = match from_stock {
                Some((on_hand, reserved)) => on_hand.sub(reserved)?,
                None => return Err(bad("Insufficient stock available")),
            };
            if available < quantity {
                return Err(bad("Insufficient stock available"));
            }
            let reference_id = tx.now().unix().saturating_mul(1000);
            let (out_id, from_quantity) = record_movement(
                tx,
                "transfer",
                stock_item_id,
                from_warehouse_id,
                quantity.neg()?,
                moved_by,
                Some("transfer"),
                Some(reference_id),
                Some("Transfer out"),
                notes.as_deref(),
            )?;
            let (_in_id, to_quantity) = record_movement(
                tx,
                "transfer",
                stock_item_id,
                to_warehouse_id,
                quantity,
                moved_by,
                Some("transfer"),
                Some(reference_id),
                Some("Transfer in"),
                notes.as_deref(),
            )?;
            tx.log(
                twb_core::Change::created("stock_movement", out_id, "Kiosk stock transfer").after(
                    &json!({
                        "movement_type": "transfer",
                        "stock_item_id": stock_item_id,
                        "from_warehouse_id": from_warehouse_id,
                        "to_warehouse_id": to_warehouse_id,
                        "quantity": quantity,
                    }),
                ),
            )?;
            tx.event(
                "stock_movement.kiosk_transfer",
                json!({
                    "id": out_id,
                    "movement_id": out_id,
                    "stock_item_id": stock_item_id,
                    "from_warehouse_id": from_warehouse_id,
                    "to_warehouse_id": to_warehouse_id,
                    "quantity": quantity,
                }),
            )?;
            Ok(TransferReply {
                success: true,
                from_quantity,
                to_quantity,
                message: "Stock transfer completed successfully".to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
}

// ---------------------------------------------------------------------------
// Timer
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
pub struct TimerInfo {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub start_time: Instant,
    pub duration_formatted: String,
}

#[derive(Debug, Serialize, TS)]
pub struct TimerStatusReply {
    pub active: bool,
    pub timer: Option<TimerInfo>,
}

pub async fn timer_status(c: Ctx) -> Result<Json<TimerStatusReply>> {
    let user = c.user()?;
    let id = user.id;
    let reply = c
        .read(move |r| {
            let active = twb_time::store::active_timer(r, id)?;
            Ok(match active {
                None => TimerStatusReply {
                    active: false,
                    timer: None,
                },
                Some(entry) => TimerStatusReply {
                    active: true,
                    timer: Some(TimerInfo {
                        id: entry.id,
                        project_id: entry.project_id,
                        project_name: entry.project.clone(),
                        task_id: entry.task_id,
                        task_name: entry.task.clone(),
                        start_time: entry.start_time,
                        duration_formatted: entry.duration_formatted,
                    }),
                },
            })
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct StartTimerReply {
    pub success: bool,
    pub timer_id: i64,
    pub message: String,
}

pub async fn start_timer(c: Ctx, Json(body): Json<Value>) -> Result<Json<StartTimerReply>> {
    let user = c.user()?;
    let Some(project_id) = int_field(&body, "project_id").filter(|id| *id != 0) else {
        return Err(bad("Project is required"));
    };
    let task_id = int_field(&body, "task_id").filter(|id| *id != 0);
    let notes = text_field(&body, "notes");
    let reply = c
        .write(move |tx| {
            let status: Option<String> = tx
                .query_row(
                    "SELECT status FROM projects WHERE id = ?1",
                    [project_id],
                    |x| x.get(0),
                )
                .optional()?;
            if status.as_deref() != Some("active") {
                return Err(bad("Invalid or inactive project"));
            }
            let allowed = twb_time::store::may_track(tx, &user, project_id).unwrap_or(false);
            if !allowed {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "You do not have access to this project",
                ));
            }
            if twb_time::store::active_timer(tx, user.id)?.is_some() {
                return Err(bad("You already have an active timer"));
            }
            if let Some(task_id) = task_id {
                let found: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM tasks WHERE id = ?1 AND project_id = ?2",
                        params![task_id, project_id],
                        |x| x.get(0),
                    )
                    .optional()?;
                if found.is_none() {
                    return Err(bad("Invalid task for selected project"));
                }
            }
            let entry = twb_time::store::start_timer(
                tx,
                &user,
                Some(project_id),
                None,
                task_id,
                notes,
                None,
                None,
            )?;
            Ok(StartTimerReply {
                success: true,
                timer_id: entry.id,
                message: "Timer started successfully".to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct StopTimerReply {
    pub success: bool,
    pub message: String,
}

pub async fn stop_timer(c: Ctx) -> Result<Json<StopTimerReply>> {
    let user = c.user()?;
    let reply = c
        .write(move |tx| {
            let Some(active) = twb_time::store::active_timer(tx, user.id)? else {
                return Err(bad("No active timer"));
            };
            twb_time::store::stop_timer(tx, &user, Some(active.id), None).map_err(|e| {
                if e.status == StatusCode::BAD_REQUEST {
                    e
                } else {
                    Error::new(StatusCode::BAD_REQUEST, "validation_error", e.message)
                }
            })?;
            Ok(StopTimerReply {
                success: true,
                message: "Timer stopped successfully".to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
}

// ---------------------------------------------------------------------------
// Workday (calls the workday area)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, TS)]
pub struct WorkdayStatusReply {
    pub active: bool,
    pub session: Option<twb_workday::model::Session>,
}

pub async fn workday_status(c: Ctx) -> Result<Json<WorkdayStatusReply>> {
    let user = c.user()?;
    let id = user.id;
    let reply = c
        .read(move |r| {
            require_workday(r, &user)?;
            let session = twb_workday::store::active_session(r, id)?;
            Ok(WorkdayStatusReply {
                active: session.is_some(),
                session,
            })
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct StartWorkdayReply {
    pub success: bool,
    pub session_id: i64,
    pub message: String,
}

pub async fn start_workday(c: Ctx, Json(body): Json<Value>) -> Result<Json<StartWorkdayReply>> {
    let user = c.user()?;
    let notes = text_field(&body, "notes");
    let reply = c
        .write(move |tx| {
            require_workday(tx, &user)?;
            let (session, _period) =
                twb_workday::store::start_workday(tx, user.id, notes, "kiosk", None)?;
            Ok(StartWorkdayReply {
                success: true,
                session_id: session.id,
                message: "Workday started".to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Serialize, TS)]
pub struct EndWorkdayReply {
    pub success: bool,
    pub message: String,
}

pub async fn end_workday(c: Ctx, Json(body): Json<Value>) -> Result<Json<EndWorkdayReply>> {
    let user = c.user()?;
    let notes = text_field(&body, "notes");
    let reply = c
        .write(move |tx| {
            require_workday(tx, &user)?;
            twb_workday::store::end_workday(tx, user.id, notes, None)?;
            Ok(EndWorkdayReply {
                success: true,
                message: "Workday ended".to_owned(),
            })
        })
        .await?;
    Ok(Json(reply))
}

/// A simple body for the doors that take no field; kept so that a client can send `{}`.
#[derive(Debug, Default, Deserialize, TS)]
pub struct Empty {}
