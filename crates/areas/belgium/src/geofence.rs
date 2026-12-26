//! Geofences: the definitions of work areas and their policies (old `app/models/geofence.py`,
//! `app/services/geofence_service.py` and the old `/admin/geofences` screens).
//!
//! The policy check on clock-in and clock-out lives in `twb_workday::geofence`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Change, Ctx, Error, Json, Path, Reader, Result, Tx};

/// The policies of a geofence: log records, warn warns, block stops the action.
pub const POLICIES: &[&str] = &["log", "warn", "block"];

/// One geofence as the old `Geofence.to_dict` sent it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Geofence {
    pub id: i64,
    pub name: String,
    pub lat: f64,
    pub lng: f64,
    pub radius_m: f64,
    pub address: Option<String>,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub is_active: bool,
    pub policy: String,
}

/// A new geofence, or a change of one. Numbers may be numbers or text (the form sends text).
#[derive(Debug, Default, Deserialize, TS)]
pub struct GeofenceInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "number")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub lat: Option<f64>,
    #[serde(default, deserialize_with = "number")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub lng: Option<f64>,
    #[serde(default, deserialize_with = "number")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub radius_m: Option<f64>,
    #[serde(default)]
    #[ts(optional)]
    pub address: Option<String>,
    #[serde(default, deserialize_with = "integer")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub project_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub policy: Option<String>,
    #[serde(default, deserialize_with = "flag")]
    #[ts(optional)]
    #[ts(type = "boolean | string | null")]
    pub is_active: Option<bool>,
}

/// The change of an existing geofence: a field that is not sent stays as it is.
#[derive(Debug, Default, Deserialize, TS)]
pub struct GeofenceChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "number")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub lat: Option<f64>,
    #[serde(default, deserialize_with = "number")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub lng: Option<f64>,
    #[serde(default, deserialize_with = "number")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub radius_m: Option<f64>,
    /// Not sent: stays. `null`: removed.
    #[serde(default, deserialize_with = "sent_text")]
    #[ts(optional)]
    pub address: Option<Option<String>>,
    /// Not sent: stays. `null`: all workdays.
    #[serde(default, deserialize_with = "sent_int")]
    #[ts(optional)]
    #[ts(type = "number | string | null")]
    pub project_id: Option<Option<i64>>,
    #[serde(default)]
    #[ts(optional)]
    pub policy: Option<String>,
    #[serde(default, deserialize_with = "flag")]
    #[ts(optional)]
    #[ts(type = "boolean | string | null")]
    pub is_active: Option<bool>,
}

fn number<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<f64>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("Enter a number.")),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(None)
            } else {
                t.parse::<f64>()
                    .map(Some)
                    .map_err(|_| serde::de::Error::custom("Enter a number."))
            }
        }
        _ => Err(serde::de::Error::custom("Enter a number.")),
    }
}

fn integer<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("Enter a whole number.")),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(None)
            } else {
                t.parse::<i64>()
                    .map(Some)
                    .map_err(|_| serde::de::Error::custom("Enter a whole number."))
            }
        }
        _ => Err(serde::de::Error::custom("Enter a whole number.")),
    }
}

fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<bool>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(b)),
        Some(Value::Number(n)) => Ok(Some(n.as_f64().is_some_and(|f| f != 0.0))),
        Some(Value::String(s)) => Ok(Some(matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ))),
        _ => Err(serde::de::Error::custom("Choose yes or no.")),
    }
}

fn sent_text<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<Value>::deserialize(d).map(|v| match v {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s)),
        Some(other) => Some(Some(other.to_string())),
    })
}

fn sent_int<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<i64>>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    match value {
        None | Some(Value::Null) => Ok(Some(None)),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(|v| Some(Some(v)))
            .ok_or_else(|| serde::de::Error::custom("Enter a whole number.")),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(Some(None))
            } else {
                t.parse::<i64>()
                    .map(|v| Some(Some(v)))
                    .map_err(|_| serde::de::Error::custom("Enter a whole number."))
            }
        }
        _ => Err(serde::de::Error::custom("Enter a whole number.")),
    }
}

const SELECT: &str = "SELECT g.id, g.name, g.lat, g.lng, g.radius_m, g.address, g.project_id,
    p.name, g.is_active, g.policy
    FROM geofences g LEFT JOIN projects p ON p.id = g.project_id";

fn read(row: &Row) -> twb_core::rusqlite::Result<Geofence> {
    Ok(Geofence {
        id: row.get(0)?,
        name: row.get(1)?,
        lat: row.get(2)?,
        lng: row.get(3)?,
        radius_m: row.get(4)?,
        address: row.get(5)?,
        project_id: row.get(6)?,
        project_name: row.get(7)?,
        is_active: row.get(8)?,
        policy: row.get(9)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Geofence>> {
    Ok(
        r.query_row(&format!("{SELECT} WHERE g.id = ?1"), [id], read)
            .optional()?,
    )
}

pub fn get(r: &Reader, id: i64) -> Result<Geofence> {
    find(r, id)?.ok_or_else(|| Error::not_found("Geofence not found"))
}

/// The active geofences by name (old `GET /api/v1/geofences`).
pub fn active(r: &Reader) -> Result<Vec<Geofence>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE g.is_active = 1 ORDER BY g.name ASC, g.id ASC"
    ))?;
    let rows = q.query_map([], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Every geofence by name (old `/admin/geofences` list).
pub fn all(r: &Reader) -> Result<Vec<Geofence>> {
    let mut q = r.prepare(&format!("{SELECT} ORDER BY g.name ASC, g.id ASC"))?;
    let rows = q.query_map([], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn clean_text(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn check_project(r: &Reader, project_id: Option<i64>) -> Result<()> {
    let Some(id) = project_id else { return Ok(()) };
    let found: bool = r.query_row(
        "SELECT count(*) > 0 FROM projects WHERE id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if found {
        Ok(())
    } else {
        Err(Error::field("project_id", "This project does not exist."))
    }
}

fn check_coordinates(lat: f64, lng: f64, radius_m: f64) -> Result<()> {
    if !(-90.0..=90.0).contains(&lat) {
        return Err(Error::field("lat", "Enter a latitude between -90 and 90."));
    }
    if !(-180.0..=180.0).contains(&lng) {
        return Err(Error::field(
            "lng",
            "Enter a longitude between -180 and 180.",
        ));
    }
    if !radius_m.is_finite() || radius_m <= 0.0 {
        return Err(Error::field("radius_m", "Enter a radius greater than 0."));
    }
    Ok(())
}

fn policy_or_default(raw: Option<String>) -> String {
    let text = raw.unwrap_or_default().trim().to_ascii_lowercase();
    if POLICIES.contains(&text.as_str()) {
        text
    } else {
        "log".to_owned()
    }
}

/// Creates a geofence (old `admin.geofences` POST).
pub fn create(tx: &Tx, input: GeofenceInput) -> Result<Geofence> {
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("name", "Name is required"))?
        .to_owned();
    let lat = input
        .lat
        .ok_or_else(|| Error::field("lat", "Enter a latitude."))?;
    let lng = input
        .lng
        .ok_or_else(|| Error::field("lng", "Enter a longitude."))?;
    let radius_m = input.radius_m.unwrap_or(100.0);
    check_coordinates(lat, lng, radius_m)?;
    check_project(tx, input.project_id)?;
    let policy = policy_or_default(input.policy);
    let address = clean_text(input.address);
    let active = input.is_active.unwrap_or(true);
    let now = tx.now();
    tx.execute(
        "INSERT INTO geofences (name, lat, lng, radius_m, address, project_id, is_active, policy,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            name,
            lat,
            lng,
            radius_m,
            address,
            input.project_id,
            active,
            policy,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let saved = get(tx, id)?;
    tx.log(Change::created("geofence", id, &saved.name).after(&saved))?;
    tx.event("geofence.created", json!({"id": id, "name": saved.name}))?;
    Ok(saved)
}

/// Changes a geofence (old `admin.edit_geofence` POST).
pub fn update(tx: &Tx, id: i64, change: GeofenceChange) -> Result<Geofence> {
    let old = get(tx, id)?;
    let name = match change.name {
        Some(raw) => {
            let text = raw.trim();
            if text.is_empty() {
                return Err(Error::field("name", "Name is required"));
            }
            text.to_owned()
        }
        None => old.name.clone(),
    };
    let lat = change.lat.unwrap_or(old.lat);
    let lng = change.lng.unwrap_or(old.lng);
    let radius_m = change.radius_m.unwrap_or(old.radius_m);
    check_coordinates(lat, lng, radius_m)?;
    let address = match change.address {
        Some(value) => clean_text(value),
        None => old.address.clone(),
    };
    let project_id = match change.project_id {
        Some(value) => value,
        None => old.project_id,
    };
    check_project(tx, project_id)?;
    let policy = match change.policy {
        Some(raw) => {
            let text = raw.trim().to_ascii_lowercase();
            if POLICIES.contains(&text.as_str()) {
                text
            } else {
                old.policy.clone()
            }
        }
        None => old.policy.clone(),
    };
    let active = change.is_active.unwrap_or(old.is_active);
    tx.execute(
        "UPDATE geofences SET name = ?1, lat = ?2, lng = ?3, radius_m = ?4, address = ?5,
             project_id = ?6, is_active = ?7, policy = ?8, updated_at = ?9 WHERE id = ?10",
        params![
            name,
            lat,
            lng,
            radius_m,
            address,
            project_id,
            active,
            policy,
            tx.now(),
            id
        ],
    )?;
    let saved = get(tx, id)?;
    tx.log(
        Change::updated("geofence", id, &saved.name)
            .before(&old)
            .after(&saved),
    )?;
    tx.event("geofence.updated", json!({"id": id, "name": saved.name}))?;
    Ok(saved)
}

/// Deletes a geofence (old `admin.delete_geofence`). Workday sessions that pointed at it keep
/// their location but lose the link, as the old program did.
pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute(
        "UPDATE workday_sessions SET geofence_id = NULL WHERE geofence_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM geofences WHERE id = ?1", [id])?;
    tx.log(Change::deleted("geofence", id, &old.name).before(&old))?;
    tx.event("geofence.deleted", json!({"id": id, "name": old.name}))
}

// ---------------------------------------------------------------------------
// Doors
// ---------------------------------------------------------------------------

pub async fn api_list_active(c: Ctx) -> Result<Json<Value>> {
    let geofences = c.read(active).await?;
    Ok(Json(
        json!({"success": true, "data": {"geofences": geofences}}),
    ))
}

pub async fn api_list_all(c: Ctx) -> Result<Json<Value>> {
    let geofences = c.read(all).await?;
    Ok(Json(json!({"geofences": geofences})))
}

pub async fn api_create(
    c: Ctx,
    Json(input): Json<GeofenceInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let geofence = c.write(move |tx| create(tx, input)).await?;
    Ok((StatusCode::CREATED, Json(json!({"geofence": geofence}))))
}

pub async fn api_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(change): Json<GeofenceChange>,
) -> Result<Json<Value>> {
    let geofence = c.write(move |tx| update(tx, id, change)).await?;
    Ok(Json(json!({"geofence": geofence})))
}

pub async fn api_delete(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    c.write(move |tx| delete(tx, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
