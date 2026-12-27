//! Compliance reports and exports (old `AttendanceComplianceService.belgium_inspector_rows`,
//! `LaborComplianceService`, `WorkforceGovernanceService.compliance_audit_events` /
//! `locked_periods_report`, `app/compliance/belgium_config.py`) and the old
//! `GET /api/v1/mileage/gps` list.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, OnceLock};

use chrono::Datelike;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{Ctx, Date, Dec4, Error, Json, Query, Reader, Result, Tx, User};

use twb_workday::model::ComplianceSettings;
use twb_workday::store as workday;

// ---------------------------------------------------------------------------
// Belgium Royal Decree configuration (old app/compliance/belgium_config.py)
// ---------------------------------------------------------------------------

const ROYAL_DECREE_VERSION: &str = "pending-2026";
const ROYAL_DECREE_EFFECTIVE: &str = "2027-01-01";
const ROYAL_DECREE_NOTES: &str = "Placeholder until Belgian implementing legislation is published. Core requirements follow CJEU C-55/18 and Loredas (2024).";

/// Old `ROYAL_DECREE_DEFAULTS`.
pub fn royal_decree_defaults() -> Value {
    json!({
        "version": ROYAL_DECREE_VERSION,
        "effective_date": ROYAL_DECREE_EFFECTIVE,
        "notes": ROYAL_DECREE_NOTES,
        "export_columns_extra": [],
        "sector_overrides": {},
    })
}

/// Old `merged_belgium_config`: the built-in defaults with the office JSON override merged in.
pub fn merged_belgium_config(r: &Reader) -> Result<Value> {
    let mut merged = royal_decree_defaults();
    let stored: String = r
        .setting("compliance_royal_decree_config")
        .unwrap_or_default();
    let text = stored.trim();
    if !text.is_empty()
        && let Ok(Value::Object(override_map)) = serde_json::from_str::<Value>(text)
        && let Some(target) = merged.as_object_mut()
    {
        for (key, value) in override_map {
            target.insert(key, value);
        }
    }
    Ok(merged)
}

/// Column keys must be `&'static str`. Extra export column names come from settings and can repeat
/// on every export, so each different name is kept once instead of being leaked again on every call.
fn intern_key(name: &str) -> &'static str {
    static KEYS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let keys = KEYS.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = keys.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = guard.get(name) {
        return found;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    guard.insert(leaked);
    leaked
}

fn extra_export_columns(decree: &Value) -> Vec<String> {
    decree
        .get("export_columns_extra")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Belgium preset and compliance settings (old AttendanceComplianceService)
// ---------------------------------------------------------------------------

/// Old `BELGIUM_PRESET`.
pub fn belgium_preset() -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    map.insert(
        "compliance_jurisdiction_preset".to_owned(),
        json!("belgium"),
    );
    map.insert("compliance_standard_daily_hours".to_owned(), json!(8));
    map.insert("compliance_standard_weekly_hours".to_owned(), json!(38));
    map.insert("compliance_break_after_hours".to_owned(), json!(6));
    map.insert("compliance_min_break_minutes".to_owned(), json!(15));
    map.insert("compliance_min_daily_rest_hours".to_owned(), json!(11));
    map.insert(
        "compliance_attendance_retention_years".to_owned(),
        json!(10),
    );
    map.insert(
        "compliance_require_workday_registration".to_owned(),
        json!(true),
    );
    map.insert("hour_limits_enabled".to_owned(), json!(true));
    map.insert("daily_hour_limit".to_owned(), json!(10));
    map.insert("weekly_hour_limit".to_owned(), json!(48));
    map
}

/// Old `apply_belgium_preset`: writes the Belgium rules to the office settings.
pub fn apply_belgium_preset(tx: &Tx) -> Result<()> {
    let values: &[(&str, &str)] = &[
        ("compliance_jurisdiction_preset", "belgium"),
        ("compliance_standard_daily_hours", "8"),
        ("compliance_standard_weekly_hours", "38"),
        ("compliance_break_after_hours", "6"),
        ("compliance_min_break_minutes", "15"),
        ("compliance_min_daily_rest_hours", "11"),
        ("compliance_attendance_retention_years", "10"),
        ("compliance_require_workday_registration", "true"),
        ("hour_limits_enabled", "true"),
        ("daily_hour_limit", "10"),
        ("weekly_hour_limit", "48"),
        ("compliance_enabled", "true"),
    ];
    for (key, value) in values {
        tx.set_setting(key, value)?;
    }
    Ok(())
}

/// The compliance rules of the office, as the old `get_compliance_settings` gave them.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ComplianceOverview {
    pub enabled: bool,
    pub jurisdiction_preset: String,
    pub standard_daily_hours: Dec4,
    pub standard_weekly_hours: Dec4,
    pub break_after_hours: Dec4,
    pub min_break_minutes: i64,
    pub min_daily_rest_hours: Dec4,
    pub retention_years: i64,
    pub require_workday_registration: bool,
    #[ts(type = "unknown | null")]
    pub royal_decree_config: Option<Value>,
    #[ts(type = "unknown")]
    pub royal_decree: Value,
    /// Old `BELGIUM_PRESET`: what the Belgium preset writes.
    #[ts(type = "Record<string, unknown>")]
    pub belgium_preset: BTreeMap<String, Value>,
}

fn overview_of(r: &Reader, settings: ComplianceSettings) -> Result<ComplianceOverview> {
    Ok(ComplianceOverview {
        enabled: settings.enabled,
        jurisdiction_preset: settings.jurisdiction_preset,
        standard_daily_hours: settings.standard_daily_hours,
        standard_weekly_hours: settings.standard_weekly_hours,
        break_after_hours: settings.break_after_hours,
        min_break_minutes: settings.min_break_minutes,
        min_daily_rest_hours: settings.min_daily_rest_hours,
        retention_years: settings.retention_years,
        require_workday_registration: settings.require_workday_registration,
        royal_decree_config: settings.royal_decree_config,
        royal_decree: merged_belgium_config(r)?,
        belgium_preset: belgium_preset(),
    })
}

/// Old `get_compliance_settings` for the office (no personal overrides).
pub fn office_compliance_settings(r: &Reader) -> Result<ComplianceOverview> {
    let settings = workday::compliance_settings(r, None)?;
    overview_of(r, settings)
}

pub async fn compliance_overview(c: Ctx) -> Result<Json<ComplianceOverview>> {
    let _ = c.user()?;
    let overview = c.read(office_compliance_settings).await?;
    Ok(Json(overview))
}

pub async fn apply_preset(c: Ctx) -> Result<Json<Value>> {
    let _ = c.user()?;
    c.write(apply_belgium_preset).await?;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// Labor-compliance presets (old app/services/labor_compliance_service.py)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    /// `default_weekly_threshold` of the old preset registry; `None` for the attendance preset.
    pub default_weekly_threshold: Option<Dec4>,
    pub settings_key: Option<String>,
}

/// Old `list_presets`.
pub fn list_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "belgium-attendance".to_owned(),
            name: "Belgium attendance (inspector)".to_owned(),
            description:
                "Daily attendance periods, breaks, rest, and overtime for Belgian labor inspection."
                    .to_owned(),
            kind: "attendance".to_owned(),
            default_weekly_threshold: None,
            settings_key: None,
        },
        Preset {
            id: "eu-wtd".to_owned(),
            name: "EU Working Time Directive".to_owned(),
            description:
                "Weekly hours vs EU WTD threshold (default 48h); flags weeks over the limit."
                    .to_owned(),
            kind: "weekly_hours".to_owned(),
            default_weekly_threshold: Some(Dec4::from_raw(480_000)),
            settings_key: Some("weekly_hour_limit".to_owned()),
        },
        Preset {
            id: "us-flsa".to_owned(),
            name: "US FLSA overtime".to_owned(),
            description: "Weekly hours with FLSA overtime (>40h/week by default).".to_owned(),
            kind: "weekly_hours".to_owned(),
            default_weekly_threshold: Some(Dec4::from_raw(400_000)),
            settings_key: Some("compliance_standard_weekly_hours".to_owned()),
        },
    ]
}

/// Old `get_preset`.
pub fn get_preset(preset_id: &str) -> Option<Preset> {
    let wanted = preset_id.trim().to_ascii_lowercase();
    list_presets().into_iter().find(|p| p.id == wanted)
}

/// Old `resolve_weekly_threshold`.
pub fn resolve_weekly_threshold(
    r: &Reader,
    preset_id: &str,
    weekly_threshold: Option<Dec4>,
) -> Result<Option<Dec4>> {
    let Some(preset) = get_preset(preset_id) else {
        return Ok(None);
    };
    if preset.kind != "weekly_hours" {
        return Ok(None);
    }
    if let Some(value) = weekly_threshold {
        return Ok(Some(value));
    }
    if let Some(key) = &preset.settings_key
        && let Ok(value) = r.setting::<Dec4>(key)
        && value > Dec4::ZERO
    {
        return Ok(Some(value));
    }
    Ok(preset
        .default_weekly_threshold
        .or_else(|| Some(Dec4::from_raw(400_000))))
}

/// One row of the weekly-hours export (old `_weekly_hours_rows`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct LaborRow {
    pub user_id: i64,
    pub username: String,
    pub display_name: String,
    pub week_year: i32,
    pub week_number: u32,
    pub week_start: Date,
    pub week_end: Date,
    pub total_hours: Dec4,
    pub weekly_threshold: Dec4,
    pub overtime_hours: Dec4,
    pub over_limit: String,
    pub earning_code: String,
    pub regular_hours: Dec4,
}

/// Old `_weekly_hours_rows`: finished time entries in the range grouped by ISO week.
#[allow(clippy::too_many_arguments)]
pub fn weekly_hours_rows(
    r: &Reader,
    start_date: Date,
    end_date: Date,
    user_id: Option<i64>,
    weekly_threshold: Dec4,
    earning_label: &str,
    overages_only: bool,
) -> Result<Vec<LaborRow>> {
    type Entry = (i64, Date, i64);
    let entries: Vec<Entry> = {
        let mut q = r.prepare(
            "SELECT user_id, work_date, coalesce(duration_seconds, 0) FROM time_entries
             WHERE end_time IS NOT NULL AND work_date >= ?1 AND work_date <= ?2
               AND (?3 IS NULL OR user_id = ?3)
             ORDER BY user_id, work_date, id",
        )?;
        let rows = q.query_map(params![start_date, end_date, user_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut buckets: BTreeMap<(i64, i32, u32), (Date, Date, i64)> = BTreeMap::new();
    for (uid, work_date, seconds) in entries {
        let iso = work_date.chrono().iso_week();
        let key = (uid, iso.year(), iso.week());
        let monday_offset = -(work_date.weekday_from_monday() as i64);
        let week_start = work_date.add_days(monday_offset);
        let week_end = week_start.add_days(6);
        let slot = buckets.entry(key).or_insert((week_start, week_end, 0));
        slot.2 += seconds;
    }
    let mut rows = Vec::new();
    for ((uid, year, week), (week_start, week_end, seconds)) in buckets {
        let user: Option<(String, Option<String>)> = r
            .query_row(
                "SELECT username, full_name FROM users WHERE id = ?1",
                [uid],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        let (username, full_name) = user.unwrap_or_else(|| (String::new(), None));
        let display_name = full_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| username.clone());
        let total = Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)?;
        let over = total.sub(weekly_threshold)?;
        let overtime = if over > Dec4::ZERO {
            over.round_to(2)?
        } else {
            Dec4::ZERO
        };
        if overages_only && overtime <= Dec4::ZERO {
            continue;
        }
        let regular = if total < weekly_threshold {
            total
        } else {
            weekly_threshold.round_to(2)?
        };
        let over_limit = if overtime > Dec4::ZERO { "yes" } else { "no" };
        rows.push(LaborRow {
            user_id: uid,
            username,
            display_name,
            week_year: year,
            week_number: week,
            week_start,
            week_end,
            total_hours: total,
            weekly_threshold,
            overtime_hours: overtime,
            over_limit: over_limit.to_owned(),
            earning_code: if overtime > Dec4::ZERO {
                earning_label.to_owned()
            } else {
                "REG".to_owned()
            },
            regular_hours: regular,
        });
    }
    rows.sort_by_key(|row| (row.week_year, row.week_number, row.user_id));
    Ok(rows)
}

/// Old `export_rows`: `(rows, meta)` for a preset.
#[allow(clippy::too_many_arguments)]
pub fn export_rows(
    r: &Reader,
    preset_id: &str,
    start_date: Date,
    end_date: Date,
    user_id: Option<i64>,
    weekly_threshold: Option<Dec4>,
    overages_only: bool,
) -> Result<(Vec<Value>, Value)> {
    let Some(preset) = get_preset(preset_id) else {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::NOT_FOUND,
            "not_found",
            "Unknown labor-compliance preset",
        ));
    };
    let mut meta = json!({
        "preset_id": preset.id,
        "preset_name": preset.name,
        "start_date": start_date.to_string(),
        "end_date": end_date.to_string(),
    });
    if preset.kind == "attendance" {
        let rows = belgium_inspector_rows(r, start_date, end_date, user_id)?;
        let values: Vec<Value> = rows
            .into_iter()
            .map(|row| serde_json::to_value(row).unwrap_or(Value::Null))
            .collect();
        return Ok((values, meta));
    }
    let threshold = resolve_weekly_threshold(r, preset_id, weekly_threshold)?
        .unwrap_or(Dec4::from_raw(400_000));
    meta["weekly_threshold"] = json!(threshold);
    let label = if preset.id == "us-flsa" {
        "OT"
    } else {
        "OVER_LIMIT"
    };
    let rows = weekly_hours_rows(
        r,
        start_date,
        end_date,
        user_id,
        threshold,
        label,
        overages_only,
    )?;
    let values: Vec<Value> = rows
        .into_iter()
        .map(|row| serde_json::to_value(row).unwrap_or(Value::Null))
        .collect();
    Ok((values, meta))
}

// ---------------------------------------------------------------------------
// Belgium inspector rows (old belgium_inspector_rows)
// ---------------------------------------------------------------------------

const BELGIUM_COLUMNS: &[&str] = &[
    "user_id",
    "username",
    "display_name",
    "work_date",
    "status",
    "absence_type",
    "time_off_request_id",
    "work_period_starts",
    "work_period_ends",
    "break_starts",
    "break_ends",
    "net_work_hours",
    "break_hours",
    "daily_rest_hours",
    "standard_daily_hours",
    "overtime_hours",
    "correction_count",
    "last_correction_reason",
    "locked",
    "locked_at",
    "has_other_employers",
    "other_employers_note",
    "royal_decree_config_version",
];

/// One row of the Belgium attendance export (old `belgium_inspector_rows`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct BelgiumRow {
    pub user_id: i64,
    pub username: String,
    pub display_name: String,
    pub work_date: Date,
    pub status: String,
    pub absence_type: String,
    pub time_off_request_id: Option<i64>,
    pub work_period_starts: String,
    pub work_period_ends: String,
    pub break_starts: String,
    pub break_ends: String,
    pub net_work_hours: Dec4,
    pub break_hours: Dec4,
    pub daily_rest_hours: Option<Dec4>,
    pub standard_daily_hours: Dec4,
    pub overtime_hours: Dec4,
    pub correction_count: i64,
    pub last_correction_reason: String,
    pub locked: String,
    pub locked_at: String,
    pub has_other_employers: String,
    pub other_employers_note: String,
    pub royal_decree_config_version: String,
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: BTreeMap<String, Value>,
}

fn base_column_set() -> HashSet<&'static str> {
    BELGIUM_COLUMNS.iter().copied().collect()
}

/// Old `belgium_inspector_rows`.
pub fn belgium_inspector_rows(
    r: &Reader,
    start_date: Date,
    end_date: Date,
    user_id: Option<i64>,
) -> Result<Vec<BelgiumRow>> {
    let decree = merged_belgium_config(r)?;
    let version = decree
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or(ROYAL_DECREE_VERSION)
        .to_owned();
    let extras = extra_export_columns(&decree);
    let known = base_column_set();
    let day_ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM daily_attendance_records
             WHERE work_date >= ?1 AND work_date <= ?2 AND (?3 IS NULL OR user_id = ?3)
             ORDER BY work_date ASC, user_id ASC, id ASC",
        )?;
        let rows = q.query_map(params![start_date, end_date, user_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut rows = Vec::with_capacity(day_ids.len());
    for day_id in day_ids {
        let day = workday::load_day(r, day_id)?;
        let user: Option<(String, Option<String>, bool, Option<String>)> = r
            .query_row(
                "SELECT username, full_name, has_other_employers, other_employers_note
                 FROM users WHERE id = ?1",
                [day.user_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )
            .optional()?;
        let (username, full_name, has_other, other_note) =
            user.unwrap_or_else(|| (String::new(), None, false, None));
        let display_name = full_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| username.clone());
        let cfg = workday::compliance_settings(r, Some(day.user_id))?;
        let work_starts = day
            .work_periods
            .iter()
            .map(|p| p.start_time.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        let work_ends = day
            .work_periods
            .iter()
            .filter_map(|p| p.end_time.map(|e| e.to_string()))
            .collect::<Vec<_>>()
            .join("; ");
        let break_starts = day
            .breaks
            .iter()
            .map(|b| b.start_time.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        let break_ends = day
            .breaks
            .iter()
            .filter_map(|b| b.end_time.map(|e| e.to_string()))
            .collect::<Vec<_>>()
            .join("; ");
        let corrections: Vec<String> = {
            let mut q = r.prepare(
                "SELECT reason FROM attendance_corrections WHERE attendance_day_id = ?1
                 ORDER BY created_at DESC, id DESC",
            )?;
            let found = q.query_map([day.id], |x| x.get(0))?;
            found.collect::<twb_core::rusqlite::Result<_>>()?
        };
        let correction_count = corrections.len() as i64;
        let last_reason = corrections.first().cloned().unwrap_or_default();
        let net = Dec4::hours_from_seconds(day.total_work_seconds.max(0))?.round_to(2)?;
        let break_hours = Dec4::hours_from_seconds(day.total_break_seconds.max(0))?.round_to(2)?;
        let rest = workday::compute_daily_rest_hours(r, day.user_id, day.work_date)?;
        let over = net.sub(cfg.standard_daily_hours)?;
        let overtime = if over > Dec4::ZERO {
            over.round_to(2)?
        } else {
            Dec4::ZERO
        };
        let mut extra = BTreeMap::new();
        for col in &extras {
            if !known.contains(col.as_str()) {
                extra.insert(col.clone(), Value::String(String::new()));
            }
        }
        rows.push(BelgiumRow {
            user_id: day.user_id,
            username,
            display_name,
            work_date: day.work_date,
            status: day.status,
            absence_type: day.leave_type_name.unwrap_or_default(),
            time_off_request_id: day.time_off_request_id,
            work_period_starts: work_starts,
            work_period_ends: work_ends,
            break_starts,
            break_ends,
            net_work_hours: net,
            break_hours,
            daily_rest_hours: rest,
            standard_daily_hours: cfg.standard_daily_hours,
            overtime_hours: overtime,
            correction_count,
            last_correction_reason: last_reason,
            locked: if day.is_locked { "yes" } else { "no" }.to_owned(),
            locked_at: day.locked_at.map(|i| i.to_string()).unwrap_or_default(),
            has_other_employers: if has_other { "yes" } else { "no" }.to_owned(),
            other_employers_note: other_note.unwrap_or_default(),
            royal_decree_config_version: version.clone(),
            extra,
        });
    }
    Ok(rows)
}

fn belgium_table(rows: &[BelgiumRow], decree: &Value) -> Table {
    let extras = extra_export_columns(decree);
    let known = base_column_set();
    let mut columns: Vec<Column> = BELGIUM_COLUMNS
        .iter()
        .map(|key| Column::new(key, *key))
        .collect();
    for col in &extras {
        if !known.contains(col.as_str()) {
            columns.push(Column::new(intern_key(col), col.clone()));
        }
    }
    let mut table = Table::new("Belgium attendance", columns);
    for row in rows {
        let mut cells = vec![
            row.user_id.into(),
            row.username.clone().into(),
            row.display_name.clone().into(),
            row.work_date.into(),
            row.status.clone().into(),
            row.absence_type.clone().into(),
            row.time_off_request_id.into(),
            row.work_period_starts.clone().into(),
            row.work_period_ends.clone().into(),
            row.break_starts.clone().into(),
            row.break_ends.clone().into(),
            row.net_work_hours.into(),
            row.break_hours.into(),
            row.daily_rest_hours.into(),
            row.standard_daily_hours.into(),
            row.overtime_hours.into(),
            row.correction_count.into(),
            row.last_correction_reason.clone().into(),
            row.locked.clone().into(),
            row.locked_at.clone().into(),
            row.has_other_employers.clone().into(),
            row.other_employers_note.clone().into(),
            row.royal_decree_config_version.clone().into(),
        ];
        for col in &extras {
            if !known.contains(col.as_str()) {
                let value = row
                    .extra
                    .get(col)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                cells.push(value.into());
            }
        }
        table.row(cells);
    }
    table
}

// ---------------------------------------------------------------------------
// Compliance audit events and locked periods (old WorkforceGovernanceService)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct AuditEvent {
    pub id: i64,
    pub created_at: String,
    pub user_id: Option<i64>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: i64,
    pub entity_name: Option<String>,
    pub change_description: Option<String>,
    pub reason: Option<String>,
}

/// Old `compliance_audit_events`.
pub fn compliance_audit_events(
    r: &Reader,
    start_date: Option<Date>,
    end_date: Option<Date>,
    user_id: Option<i64>,
) -> Result<Vec<AuditEvent>> {
    let tz = r.office_zone()?;
    let from = match start_date {
        Some(day) => Some(twb_core::Instant::from_local(
            day,
            chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default(),
            tz,
        )?),
        None => None,
    };
    let to = match end_date {
        Some(day) => Some(twb_core::Instant::from_local(
            day.add_days(1),
            chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default(),
            tz,
        )?),
        None => None,
    };
    let mut q = r.prepare(
        "SELECT id, created_at, user_id, action, entity_type, entity_id, entity_name,
                change_description, reason
         FROM audit_logs
         WHERE (?1 IS NULL OR created_at >= ?1) AND (?2 IS NULL OR created_at < ?2)
           AND (?3 IS NULL OR user_id = ?3)
           AND (
                twb_lower(entity_type) LIKE '%timeentry%'
                OR twb_lower(entity_type) LIKE '%timesheet%'
                OR twb_lower(entity_type) LIKE '%attendance%'
                OR twb_lower(entity_type) IN ('dailyattendancerecord', 'attendanceworkperiod', 'attendancebreak', 'attendancecorrection')
           )
         ORDER BY created_at DESC, id DESC LIMIT 5000",
    )?;
    let rows = q.query_map(params![from, to, user_id], |x| {
        Ok(AuditEvent {
            id: x.get(0)?,
            created_at: x
                .get::<_, Option<twb_core::Instant>>(1)?
                .map(|i| i.to_string())
                .unwrap_or_default(),
            user_id: x.get(2)?,
            action: x.get(3)?,
            entity_type: x.get(4)?,
            entity_id: x.get(5)?,
            entity_name: x.get(6)?,
            change_description: x.get(7)?,
            reason: x.get(8)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn audit_table(rows: &[AuditEvent]) -> Table {
    let columns = vec![
        Column::new("id", "id"),
        Column::new("created_at", "created_at"),
        Column::new("user_id", "user_id"),
        Column::new("action", "action"),
        Column::new("entity_type", "entity_type"),
        Column::new("entity_id", "entity_id"),
        Column::new("entity_name", "entity_name"),
        Column::new("change_description", "change_description"),
        Column::new("reason", "reason"),
    ];
    let mut table = Table::new("Compliance audit events", columns);
    for row in rows {
        table.row(vec![
            row.id.into(),
            row.created_at.clone().into(),
            row.user_id.into(),
            row.action.clone().into(),
            row.entity_type.clone().into(),
            row.entity_id.into(),
            row.entity_name.clone().into(),
            row.change_description.clone().into(),
            row.reason.clone().into(),
        ]);
    }
    table
}

// ---------------------------------------------------------------------------
// GPS track list (old GPSTrackingService.get_user_tracks and GET /api/v1/mileage/gps)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct GpsTrack {
    pub id: i64,
    pub expense_id: Option<i64>,
    pub user_id: i64,
    pub start_location: Option<String>,
    pub end_location: Option<String>,
    pub start_latitude: Option<f64>,
    pub start_longitude: Option<f64>,
    pub end_latitude: Option<f64>,
    pub end_longitude: Option<f64>,
    pub distance_km: Option<Dec4>,
    pub distance_miles: Option<Dec4>,
    #[ts(type = "unknown | null")]
    pub track_points: Option<Value>,
    pub started_at: twb_core::Instant,
    pub ended_at: Option<twb_core::Instant>,
    pub duration_seconds: Option<i64>,
    pub method: String,
    pub notes: Option<String>,
}

/// Old `get_user_tracks`: the newest tracks of a person in a date range (default 50).
pub fn gps_tracks(
    r: &Reader,
    user_id: i64,
    start: Option<twb_core::Instant>,
    end: Option<twb_core::Instant>,
    limit: i64,
) -> Result<Vec<GpsTrack>> {
    let mut q = r.prepare(
        "SELECT id, expense_id, user_id, start_location, end_location, start_latitude,
                start_longitude, end_latitude, end_longitude, distance_km, distance_miles,
                track_points, started_at, ended_at, duration_seconds, method, notes
         FROM mileage_tracks
         WHERE user_id = ?1 AND (?2 IS NULL OR started_at >= ?2) AND (?3 IS NULL OR started_at < ?3)
         ORDER BY started_at DESC, id DESC LIMIT ?4",
    )?;
    let rows = q.query_map(params![user_id, start, end, limit], |x| {
        let points: Option<String> = x.get(11)?;
        let track_points = points
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        Ok(GpsTrack {
            id: x.get(0)?,
            expense_id: x.get(1)?,
            user_id: x.get(2)?,
            start_location: x.get(3)?,
            end_location: x.get(4)?,
            start_latitude: x.get(5)?,
            start_longitude: x.get(6)?,
            end_latitude: x.get(7)?,
            end_longitude: x.get(8)?,
            distance_km: x.get(9)?,
            distance_miles: x.get(10)?,
            track_points,
            started_at: x.get(12)?,
            ended_at: x.get(13)?,
            duration_seconds: x.get(14)?,
            method: x.get(15)?,
            notes: x.get(16)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------------------
// Doors and query helpers
// ---------------------------------------------------------------------------

fn query_date(raw: Option<&str>, field: &str) -> Result<Option<Date>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(text) => Date::parse(text)
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a date, like 2026-03-04.")),
    }
}

fn query_i64(raw: Option<&str>, field: &str) -> Result<Option<i64>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(text) => text
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a whole number.")),
    }
}

fn query_flag(raw: Option<&str>) -> bool {
    raw.map(|s| s.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn query_instant(
    raw: Option<&str>,
    office: twb_core::Tz,
    end_of_day: bool,
) -> Option<twb_core::Instant> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(instant) = twb_core::Instant::parse(text) {
        return Some(instant);
    }
    let day = Date::parse(text).ok()?;
    let midnight = chrono::NaiveTime::from_hms_opt(0, 0, 0)?;
    let base = if end_of_day { day.add_days(1) } else { day };
    twb_core::Instant::from_local(base, midnight, office).ok()
}

fn require_approver(r: &Reader, user: &User) -> Result<()> {
    if twb_approvals::store::is_approver(r, user)? {
        Ok(())
    } else {
        Err(Error::forbidden())
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct ReportQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    user_id: Option<String>,
    weekly_threshold: Option<String>,
    overages_only: Option<String>,
    format: Option<String>,
}

fn report_range(q: &ReportQuery) -> Result<(Date, Date)> {
    let missing = || {
        Error::field(
            "start_date",
            "start_date and end_date are required (YYYY-MM-DD)",
        )
    };
    let start = query_date(q.start_date.as_deref(), "start_date")?.ok_or_else(missing)?;
    let end = query_date(q.end_date.as_deref(), "end_date")?.ok_or_else(missing)?;
    Ok((start, end))
}

/// `GET /api/v1/reports/compliance/belgium-attendance` (old API v1).
pub async fn belgium_attendance(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let (start, end) = report_range(&q)?;
    let requested = query_i64(q.user_id.as_deref(), "user_id")?;
    let user_id = if user.is_admin {
        requested
    } else {
        Some(user.id)
    };
    let rows = c
        .read(move |r| belgium_inspector_rows(r, start, end, user_id))
        .await?;
    let count = rows.len();
    Ok(Json(json!({
        "success": true,
        "data": {"rows": rows, "count": count}
    })))
}

/// `GET /api/v1/reports/compliance/belgium-attendance.csv` (old `/workforce/reports/belgium-attendance.csv`).
pub async fn belgium_attendance_csv(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Response> {
    let user = c.user()?;
    require_approver_read(&c, &user).await?;
    let (start, end) = report_range(&q)?;
    let requested = query_i64(q.user_id.as_deref(), "user_id")?;
    let user_id = if user.is_admin {
        requested
    } else {
        Some(user.id)
    };
    let (rows, decree) = c
        .read(move |r| {
            let rows = belgium_inspector_rows(r, start, end, user_id)?;
            let decree = merged_belgium_config(r)?;
            Ok((rows, decree))
        })
        .await?;
    let table = belgium_table(&rows, &decree);
    let name = format!("belgium_attendance_{start}_{end}");
    table.download(&user, ExportFormat::Csv, &name, ',')
}

async fn require_approver_read(c: &Ctx, user: &User) -> Result<()> {
    let user = user.clone();
    c.read(move |r| require_approver(r, &user)).await
}

/// `GET /api/v1/reports/compliance/locked-periods` (old API v1).
pub async fn locked_periods(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    require_approver_read(&c, &user).await?;
    let start = query_date(q.start_date.as_deref(), "start_date")?;
    let end = query_date(q.end_date.as_deref(), "end_date")?;
    let rows = c
        .read(move |r| twb_approvals::store::locked_periods_report(r, start, end))
        .await?;
    Ok(Json(json!({"locked_periods": rows})))
}

/// `GET /api/v1/reports/compliance/audit-events` (old API v1).
pub async fn audit_events(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    require_approver_read(&c, &user).await?;
    let start = query_date(q.start_date.as_deref(), "start_date")?;
    let end = query_date(q.end_date.as_deref(), "end_date")?;
    let user_id = query_i64(q.user_id.as_deref(), "user_id")?;
    let rows = c
        .read(move |r| compliance_audit_events(r, start, end, user_id))
        .await?;
    Ok(Json(json!({"audit_events": rows})))
}

/// `GET /api/v1/reports/compliance/audit-events.csv` (old `/workforce/reports/audit-events.csv`).
pub async fn audit_events_csv(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Response> {
    let user = c.user()?;
    require_approver_read(&c, &user).await?;
    let start = query_date(q.start_date.as_deref(), "start_date")?;
    let end = query_date(q.end_date.as_deref(), "end_date")?;
    let requested = query_i64(q.user_id.as_deref(), "user_id")?;
    let user_id = if user.is_admin {
        requested
    } else {
        Some(user.id)
    };
    let rows = c
        .read(move |r| compliance_audit_events(r, start, end, user_id))
        .await?;
    let table = audit_table(&rows);
    table.download(&user, ExportFormat::Csv, "compliance_audit_events", ',')
}

/// `GET /api/v1/reports/labor-compliance` (old `labor_compliance_presets_api`).
pub async fn labor_presets(c: Ctx) -> Result<Json<Value>> {
    let _ = c.user()?;
    Ok(Json(json!({"presets": list_presets()})))
}

fn csv_response(table: Table, user: &User, name: &str) -> Result<Response> {
    table.download(user, ExportFormat::Csv, name, ',')
}

/// `GET /api/v1/reports/labor-compliance/{preset_id}` (old API v1, JSON or `?format=csv`).
pub async fn labor_report(
    c: Ctx,
    twb_core::Path(preset_id): twb_core::Path<String>,
    Query(q): Query<ReportQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let (start, end) = report_range(&q)?;
    let requested = query_i64(q.user_id.as_deref(), "user_id")?;
    if !user.is_admin
        && let Some(requested) = requested
        && requested != user.id
    {
        return Err(Error::forbidden());
    }
    let user_id = if user.is_admin {
        requested
    } else {
        Some(user.id)
    };
    let threshold = q
        .weekly_threshold
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| Dec4::parse(s).ok());
    let overages_only = query_flag(q.overages_only.as_deref());
    let format = q
        .format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("json")
        .to_ascii_lowercase();
    let pid = preset_id.clone();
    let (rows, meta) = c
        .read(move |r| export_rows(r, &pid, start, end, user_id, threshold, overages_only))
        .await?;
    if format == "csv" {
        let table = rows_table(&rows);
        let slug = meta
            .get("preset_id")
            .and_then(Value::as_str)
            .unwrap_or(&preset_id);
        let name = format!("{slug}_{start}_{end}");
        return csv_response(table, &user, &name);
    }
    let count = rows.len();
    let value = json!({"meta": meta, "rows": rows, "count": count});
    Ok(Json(value).into_response())
}

fn rows_table(rows: &[Value]) -> Table {
    let Some(first) = rows.first().and_then(Value::as_object) else {
        let columns = vec![Column::new("message", "message")];
        let mut table = Table::new("Labor compliance", columns);
        table.row(vec!["No records in range".into()]);
        return table;
    };
    let keys: Vec<(&'static str, String)> =
        first.keys().map(|k| (intern_key(k), k.clone())).collect();
    let columns: Vec<Column> = keys
        .iter()
        .map(|(key, label)| Column::new(key, label.clone()))
        .collect();
    let mut table = Table::new("Labor compliance", columns);
    for row in rows {
        let Some(map) = row.as_object() else { continue };
        let cells: Vec<twb_core::table::Cell> = keys
            .iter()
            .map(|(_, label)| match map.get(label) {
                None | Some(Value::Null) => twb_core::table::Cell::Empty,
                Some(Value::String(s)) => twb_core::table::Cell::Text(s.clone()),
                Some(Value::Number(n)) => {
                    if let Some(i) = n.as_i64() {
                        twb_core::table::Cell::Int(i)
                    } else if let Ok(d) = Dec4::parse(&n.to_string()) {
                        twb_core::table::Cell::Number(d)
                    } else {
                        twb_core::table::Cell::Text(n.to_string())
                    }
                }
                Some(Value::Bool(b)) => twb_core::table::Cell::Bool(*b),
                Some(other) => twb_core::table::Cell::Text(other.to_string()),
            })
            .collect();
        table.row(cells);
    }
    table
}

/// `GET /api/v1/mileage/gps` (old `mileage_gps_list_api`).
pub async fn gps_tracks_api(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let office = c.read(|r| r.office_zone()).await?;
    let start = query_instant(q.start_date.as_deref(), office, false);
    let end = query_instant(q.end_date.as_deref(), office, true);
    let requested = query_i64(q.user_id.as_deref(), "user_id")?;
    let user_id = if user.is_admin {
        requested.unwrap_or(user.id)
    } else {
        user.id
    };
    let tracks = c
        .read(move |r| gps_tracks(r, user_id, start, end, 50))
        .await?;
    Ok(Json(json!({"tracks": tracks})))
}

/// The handler named in `lib.rs` for the GPS list.
pub async fn gps_tracks_handler(c: Ctx, q: Query<ReportQuery>) -> Result<Json<Value>> {
    gps_tracks_api(c, q).await
}

/// After a settings page is saved: choosing the Belgium rule set applies all of its rules.
pub fn settings_saved(
    tx: &Tx,
    _page: &str,
    input: &twb_core::serde_json::Map<String, twb_core::serde_json::Value>,
) -> Result<()> {
    let belgium = input
        .get("compliance_jurisdiction_preset")
        .and_then(twb_core::serde_json::Value::as_str)
        .map(str::trim)
        == Some("belgium");
    if belgium {
        apply_belgium_preset(tx)?;
    }
    Ok(())
}
