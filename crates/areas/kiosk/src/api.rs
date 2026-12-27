//! The doors of the kiosk. Old doors of `app/routes/kiosk.py` keep their paths
//! (`/api/kiosk/...`); a small status door for the new screen is added under `/api/v1/kiosk/`.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Ctx, Dec4, Error, Instant, Json, Reader, Result, User};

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
    let user = c.user()?;
    let warehouses = c
        .read(move |r| {
            let mut all = Vec::new();
            let mut page = 1u32;
            loop {
                let query = twb_core::ListQuery {
                    page: Some(page),
                    per_page: Some(100),
                    ..twb_core::ListQuery::default()
                };
                let found = twb_stock::warehouses::page(r, &user, None, true, &query)?;
                let total = found.total;
                all.extend(found.items.into_iter().map(|w| WarehouseChoice {
                    id: w.id,
                    name: w.name,
                    code: w.code,
                }));
                if (all.len() as i64) >= total {
                    break;
                }
                page += 1;
            }
            Ok(WarehouseList { warehouses: all })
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
    let user = c.user()?;
    let projects = c
        .read(move |r| {
            let allowed = user.time_project_ids(r)?;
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
            let projects: Vec<ProjectChoice> = rows
                .collect::<twb_core::rusqlite::Result<_>>()?;
            Ok(ProjectList {
                projects: projects
                    .into_iter()
                    .filter(|p| allowed.as_ref().is_none_or(|ids| ids.contains(&p.id)))
                    .collect(),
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
            let by_barcode: Option<i64> = r
                .query_row(
                    "SELECT id FROM stock_items WHERE barcode = ?1 AND is_active = 1 ORDER BY id LIMIT 1",
                    [&barcode],
                    |x| x.get(0),
                )
                .optional()?;
            let found_id = match by_barcode {
                Some(id) => Some(id),
                None => r
                    .query_row(
                        "SELECT id FROM stock_items WHERE twb_lower(sku) = twb_lower(?1) AND is_active = 1 ORDER BY id LIMIT 1",
                        [&barcode],
                        |x| x.get(0),
                    )
                    .optional()?,
            };
            let found_id = found_id.ok_or_else(|| not_found("Item not found"))?;
            let stock_item = twb_stock::items::find(r, found_id)?
                .filter(|item| item.is_active)
                .ok_or_else(|| not_found("Item not found"))?;
            let item = KioskItem {
                id: stock_item.id,
                sku: stock_item.sku,
                name: stock_item.name,
                barcode: stock_item.barcode,
                unit: stock_item.unit,
                description: stock_item.description,
                category: stock_item.category,
                image_url: stock_item.image_url,
                is_trackable: stock_item.is_trackable,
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
            if !twb_stock::items::find(tx, stock_item_id)?.is_some_and(|item| item.is_active) {
                return Err(not_found("Item not found or inactive"));
            }
            if !twb_stock::warehouses::find(tx, warehouse_id)?.is_some_and(|w| w.is_active) {
                return Err(not_found("Warehouse not found or inactive"));
            }
            let movement = twb_stock::movements::create_adjustment(
                tx,
                stock_item_id,
                warehouse_id,
                quantity,
                Some(reason.clone()),
                notes.clone(),
                None,
                moved_by,
            )?;
            let new_quantity =
                twb_stock::movements::stock_row(tx, warehouse_id, stock_item_id)?.quantity_on_hand;
            tx.event(
                "stock_movement.kiosk_adjustment",
                json!({
                    "id": movement.id,
                    "movement_id": movement.id,
                    "stock_item_id": stock_item_id,
                    "warehouse_id": warehouse_id,
                    "quantity": quantity,
                }),
            )?;
            Ok(AdjustReply {
                success: true,
                movement_id: movement.id,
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
            if !twb_stock::items::find(tx, stock_item_id)?.is_some_and(|item| item.is_active) {
                return Err(not_found("Item not found or inactive"));
            }
            if !twb_stock::warehouses::find(tx, from_warehouse_id)?.is_some_and(|w| w.is_active) {
                return Err(not_found("Source warehouse not found or inactive"));
            }
            if !twb_stock::warehouses::find(tx, to_warehouse_id)?.is_some_and(|w| w.is_active) {
                return Err(not_found("Destination warehouse not found or inactive"));
            }
            let available: Option<Dec4> = tx
                .query_row(
                    "SELECT quantity_on_hand - quantity_reserved FROM warehouse_stock
                     WHERE warehouse_id = ?1 AND stock_item_id = ?2",
                    params![from_warehouse_id, stock_item_id],
                    |x| x.get(0),
                )
                .optional()?;
            if !available.is_some_and(|avail| avail >= quantity) {
                return Err(bad("Insufficient stock available"));
            }
            let (reference_id, out_id, _in_id) = twb_stock::movements::create_transfer(
                tx,
                stock_item_id,
                from_warehouse_id,
                to_warehouse_id,
                quantity,
                moved_by,
                notes.clone(),
                None,
            )?;
            let from_quantity =
                twb_stock::movements::stock_row(tx, from_warehouse_id, stock_item_id)?
                    .quantity_on_hand;
            let to_quantity = twb_stock::movements::stock_row(tx, to_warehouse_id, stock_item_id)?
                .quantity_on_hand;
            tx.event(
                "stock_movement.kiosk_transfer",
                json!({
                    "id": out_id,
                    "movement_id": out_id,
                    "reference_id": reference_id,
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
            let allowed = twb_time::store::may_track(tx, &user, project_id)?;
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

// ---------------------------------------------------------------------------
// Kiosk sign-in (old /kiosk/login): the grid of active people, then the password.
// ---------------------------------------------------------------------------

/// The `auth_method` of the office: none | local | oidc | ldap | saml | both | all.
fn kiosk_auth_method(r: &Reader) -> String {
    let raw = if r.registry().settings.contains_key("auth_method") {
        r.setting::<String>("auth_method").unwrap_or_default()
    } else {
        String::new()
    };
    let value = raw.trim().to_lowercase();
    match value.as_str() {
        "none" | "local" | "oidc" | "ldap" | "saml" | "both" | "all" => value,
        _ => "local".to_owned(),
    }
}

/// Kiosk has no single sign-on path: OIDC-only and SAML-only offices are refused.
fn kiosk_sso_only(method: &str) -> bool {
    matches!(method, "oidc" | "saml")
}

/// The password is needed in every mode except `none` (trusted environments).
fn kiosk_requires_password(method: &str) -> bool {
    method != "none"
}

#[derive(Debug, Serialize, TS)]
pub struct KioskPerson {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct KioskLoginPeople {
    pub enabled: bool,
    pub sso_only: bool,
    pub requires_password: bool,
    pub people: Vec<KioskPerson>,
}

/// `GET /api/v1/kiosk/login/people`: the active people for the grid of the kiosk sign-in page.
pub async fn kiosk_login_people(c: Ctx) -> Result<Json<KioskLoginPeople>> {
    let info = c
        .read(|r| {
            let enabled = r.setting::<bool>("kiosk_mode_enabled").unwrap_or(false);
            let method = kiosk_auth_method(r);
            let sso_only = kiosk_sso_only(&method);
            let requires_password = kiosk_requires_password(&method);
            let mut people = Vec::new();
            if enabled && !sso_only {
                let mut q = r.prepare(
                    "SELECT id, username, coalesce(nullif(trim(full_name), ''), username)
                     FROM users WHERE is_active = 1 AND portal_only = 0
                     ORDER BY username ASC LIMIT 500",
                )?;
                let rows = q.query_map([], |row| {
                    Ok(KioskPerson {
                        id: row.get(0)?,
                        username: row.get(1)?,
                        display_name: row.get(2)?,
                    })
                })?;
                people = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            }
            Ok(KioskLoginPeople {
                enabled,
                sso_only,
                requires_password,
                people,
            })
        })
        .await?;
    Ok(Json(info))
}

#[derive(Debug, Deserialize)]
pub struct KioskLoginInput {
    username: String,
    #[serde(default)]
    password: String,
}

/// `POST /api/v1/kiosk/login`: quick sign-in for the kiosk (never "remember").
pub async fn kiosk_login(c: Ctx, Json(input): Json<KioskLoginInput>) -> Result<Response> {
    let bad = |code: &'static str, message: &'static str| {
        Error::new(StatusCode::FORBIDDEN, code, message)
    };
    let enabled = c
        .read(|r| Ok(r.setting::<bool>("kiosk_mode_enabled").unwrap_or(false)))
        .await?;
    if !enabled {
        return Err(bad(
            "kiosk_disabled",
            "Kiosk mode is not enabled. Please contact an administrator.",
        ));
    }
    let method = c.read(|r| Ok(kiosk_auth_method(r))).await?;
    if kiosk_sso_only(&method) {
        return Err(bad(
            "sso_only",
            "Kiosk login is not available with SSO-only authentication.",
        ));
    }
    let username = input.username.trim().to_lowercase();
    if username.is_empty() {
        return Err(Error::field("username", "Username is required"));
    }
    let wrong = || {
        Error::new(
            StatusCode::UNAUTHORIZED,
            "wrong_login",
            "Invalid username or password",
        )
    };
    let ip = c.ip;
    let (attempt, delay) = c
        .write({
            let name = username.clone();
            move |tx| {
                twb_core::auth::check_attempts(tx, ip, &name)?;
                twb_core::auth::record_failure(tx, ip, &name)?;
                let attempt = tx.last_insert_rowid();
                Ok((attempt, twb_core::auth::name_delay(tx, &name)?))
            }
        })
        .await?;
    twb_core::tokio::time::sleep(delay).await;
    let name = username.clone();
    let found: Option<(i64, Option<String>, bool, String, bool)> = c
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT id, password_hash, is_active, role,
                        EXISTS (SELECT 1 FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                                WHERE ur.user_id = users.id AND ro.name IN ('admin', 'super_admin'))
                 FROM users WHERE username = ?1 AND portal_only = 0",
            )?;
            let mut rows = q.query_map([name], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?;
            Ok(rows.next().transpose()?)
        })
        .await?;
    let Some((id, hash, active, role, admin_role)) = found.filter(|f| f.2) else {
        return Err(wrong());
    };
    let _ = active;
    // An administrator by any role (the old `role` column or an assigned admin role) must type
    // their password, also when the office signs in without passwords (`auth_method` none) and
    // has no password set yet.
    let is_admin = role == "admin" || role == "super_admin" || admin_role;
    let office_password = kiosk_requires_password(&method);
    let needs_password = office_password || is_admin;
    if needs_password {
        let Some(hash) = hash else {
            return Err(Error::new(
                StatusCode::UNAUTHORIZED,
                "wrong_login",
                if is_admin && !office_password {
                    "Administrator accounts require a password before kiosk login."
                } else {
                    "No password is set for this account. Please set a password in your profile first."
                },
            ));
        };
        let password = input.password.clone();
        let right = twb_core::tokio::task::spawn_blocking(move || {
            twb_core::auth::verify_password(&password, Some(&hash))
        })
        .await
        .map_err(Error::internal)?;
        if !right || input.password.is_empty() {
            return Err(wrong());
        }
    }
    let username_for_log = username.clone();
    let (user, token) = c
        .write(move |tx| {
            tx.execute("DELETE FROM core_login_attempts WHERE id = ?1", [attempt])?;
            tx.log(
                twb_core::Change::new("login", "user", id, &username_for_log)
                    .describe("Kiosk sign-in"),
            )?;
            let token = twb_core::auth::create_session(tx, id, false)?;
            let user = User::load(tx, id)?.ok_or_else(wrong)?;
            Ok((user, token))
        })
        .await?;
    let cookie = twb_core::auth::session_cookie(&token, false, c.https);
    let body = json!({
        "ok": true,
        "user": {
            "id": user.id,
            "username": user.username,
            "name": user.display_name(),
            "full_name": user.full_name,
            "email": user.email,
            "role": user.role,
            "roles": user.roles,
            "is_admin": user.is_admin,
        },
    });
    let mut response = Json(body).into_response();
    response.headers_mut().insert(
        twb_core::axum::http::header::SET_COOKIE,
        twb_core::axum::http::header::HeaderValue::from_str(&cookie).map_err(Error::internal)?,
    );
    Ok(response)
}
