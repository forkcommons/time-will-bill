//! Geofence checks for clock-in and clock-out (old `GeofenceService`).

use serde_json::{Value, json};
use twb_core::rusqlite::params;
use twb_core::{Reader, Result};

#[derive(Debug, Clone)]
struct Geofence {
    id: i64,
    name: String,
    lat: f64,
    lng: f64,
    radius_m: f64,
    policy: String,
}

fn policy_rank(policy: &str) -> u8 {
    match policy {
        "block" => 2,
        "warn" => 1,
        _ => 0,
    }
}

fn action_of(policy: &str) -> &'static str {
    match policy {
        "block" => "block",
        "warn" => "warn",
        _ => "allow",
    }
}

fn strictest(geofences: &[Geofence]) -> String {
    let mut policy = "log".to_owned();
    for geofence in geofences {
        if policy_rank(&geofence.policy) > policy_rank(&policy) {
            policy = geofence.policy.clone();
        }
    }
    policy
}

/// Great-circle distance in metres.
pub fn haversine_distance_m(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let to_rad = |deg: f64| deg.to_radians();
    let dlat = to_rad(lat2 - lat1);
    let dlng = to_rad(lng2 - lng1);
    let a = (dlat / 2.0).sin().powi(2)
        + to_rad(lat1).cos() * to_rad(lat2).cos() * (dlng / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    EARTH_RADIUS_M * c
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn applicable(r: &Reader) -> Result<Vec<Geofence>> {
    let mut q = r.prepare(
        "SELECT id, name, lat, lng, radius_m, policy FROM geofences WHERE is_active = 1 ORDER BY id",
    )?;
    let rows = q.query_map([], |x| {
        Ok(Geofence {
            id: x.get(0)?,
            name: x.get(1)?,
            lat: x.get(2)?,
            lng: x.get(3)?,
            radius_m: x.get(4)?,
            policy: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

struct Nearest {
    id: i64,
    name: String,
    distance_m: f64,
}

struct Check {
    inside: Option<i64>,
    geofence_id: Option<i64>,
    distance_m: Option<f64>,
    nearest: Option<Nearest>,
}

fn check_point(geofences: &[Geofence], lat: f64, lng: f64) -> Check {
    let mut nearest: Option<Nearest> = None;
    for geofence in geofences {
        let distance = haversine_distance_m(lat, lng, geofence.lat, geofence.lng);
        let inside = distance <= geofence.radius_m;
        if nearest
            .as_ref()
            .is_none_or(|current| distance < current.distance_m)
        {
            nearest = Some(Nearest {
                id: geofence.id,
                name: geofence.name.clone(),
                distance_m: distance,
            });
        }
        if inside {
            return Check {
                inside: Some(geofence.id),
                geofence_id: Some(geofence.id),
                distance_m: Some(round1(distance)),
                nearest,
            };
        }
    }
    Check {
        inside: None,
        geofence_id: None,
        distance_m: nearest.as_ref().map(|n| round1(n.distance_m)),
        nearest,
    }
}

/// What the geofence policy says about a clock-in or clock-out (old `enforce_policy`).
#[derive(Debug, Clone)]
pub struct Enforcement {
    pub action: String,
    pub geofence_status: String,
    pub geofence_id: Option<i64>,
    pub distance_m: Option<f64>,
    pub message: Option<String>,
    pub violation: Option<Value>,
}

impl Enforcement {
    pub fn payload(&self) -> Value {
        json!({
            "action": self.action,
            "status": self.geofence_status,
            "geofence_id": self.geofence_id,
            "distance_m": self.distance_m,
            "message": self.message,
            "violation": self.violation,
        })
    }

    pub fn blocked(&self) -> bool {
        self.action == "block"
    }

    pub fn warned(&self) -> bool {
        self.action == "warn"
    }
}

/// Old `GeofenceService.enforce_policy`.
pub fn enforce_policy(r: &Reader, lat: Option<f64>, lng: Option<f64>) -> Result<Enforcement> {
    let geofences = applicable(r)?;
    if geofences.is_empty() {
        return Ok(Enforcement {
            action: "allow".to_owned(),
            geofence_status: "no_geofences".to_owned(),
            geofence_id: None,
            distance_m: None,
            message: None,
            violation: None,
        });
    }
    let (Some(lat), Some(lng)) = (lat, lng) else {
        let policy = strictest(&geofences);
        let action = action_of(&policy).to_owned();
        let message = if action == "allow" {
            None
        } else {
            Some("Location is required for geofenced attendance.".to_owned())
        };
        return Ok(Enforcement {
            action,
            geofence_status: "unknown".to_owned(),
            geofence_id: None,
            distance_m: None,
            message,
            violation: Some(json!({"reason": "missing_location", "policy": policy})),
        });
    };
    let check = check_point(&geofences, lat, lng);
    if check.inside.is_some() {
        return Ok(Enforcement {
            action: "allow".to_owned(),
            geofence_status: "inside".to_owned(),
            geofence_id: check.geofence_id,
            distance_m: check.distance_m,
            message: None,
            violation: None,
        });
    }
    let policy = strictest(&geofences);
    let action = action_of(&policy).to_owned();
    let nearest = check.nearest.as_ref();
    let name = nearest
        .map(|n| n.name.clone())
        .unwrap_or_else(|| "work area".to_owned());
    let message = match check.distance_m {
        Some(distance) => format!("You are {distance:.0} m outside {name}."),
        None => format!("You are outside the approved work area ({name})."),
    };
    let violation = json!({
        "policy": policy,
        "nearest_geofence_id": nearest.map(|n| n.id),
        "nearest_geofence_name": nearest.map(|n| n.name.clone()),
        "distance_m": check.distance_m,
    });
    Ok(Enforcement {
        action,
        geofence_status: "outside".to_owned(),
        geofence_id: None,
        distance_m: check.distance_m,
        message: Some(message),
        violation: Some(violation),
    })
}

/// Writes the location and the geofence result on a session row.
#[allow(clippy::too_many_arguments)]
pub fn apply_to_session(
    tx: &twb_core::Tx,
    session_id: i64,
    lat: Option<f64>,
    lng: Option<f64>,
    accuracy_m: Option<f64>,
    enforcement: &Enforcement,
    work_period_id: Option<i64>,
) -> Result<()> {
    let _ = work_period_id;
    tx.execute(
        "UPDATE workday_sessions SET latitude = ?1, longitude = ?2, accuracy_m = ?3, geofence_id = ?4,
             geofence_status = ?5, updated_at = ?6 WHERE id = ?7",
        params![
            lat,
            lng,
            accuracy_m,
            enforcement.geofence_id,
            enforcement.geofence_status,
            tx.now(),
            session_id
        ],
    )?;
    Ok(())
}
