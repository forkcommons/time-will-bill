//! Payroll export templates and the payroll push to Gusto / ADP.
//! Old code: `app/models/payroll_export_template.py`, `app/models/payroll_sync_log.py`,
//! `app/services/payroll_sync_service.py`, `app/routes/admin.py` (payroll templates) and
//! `app/routes/workforce.py` (payroll push).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{App, Change, Date, Dec4, Error, Instant, Reader, Result, Tx, http};

use crate::providers::{self, SyncResult, TestResult};
use crate::store::{Credentials, Integration};

pub const DEFAULT_COLUMNS: &[&str] = &[
    "user_id",
    "username",
    "employee_id",
    "week_year",
    "week_number",
    "period_start",
    "period_end",
    "project_code",
    "hours",
    "billable_hours",
    "non_billable_hours",
    "rate",
    "amount",
    "earning_code",
    "cost_center",
];

pub const GROUPINGS: &[&str] = &["week", "day", "project"];
pub const FORMATS: &[&str] = &["csv", "xlsx"];
pub const PAYROLL_PROVIDERS: &[&str] = &["gusto", "adp"];

#[derive(Debug, Clone, Serialize, TS)]
pub struct PayrollTemplate {
    pub id: i64,
    pub name: String,
    pub columns: Vec<String>,
    pub grouping: String,
    pub filters: Value,
    pub format: String,
    pub delimiter: String,
    pub is_default: bool,
    pub is_builtin: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PayrollSyncLog {
    pub id: i64,
    pub provider: String,
    pub integration_id: Option<i64>,
    pub period_start: Date,
    pub period_end: Date,
    pub status: String,
    pub employee_count: i64,
    pub hours_total: Dec4,
    pub external_batch_id: Option<String>,
    pub error_message: Option<String>,
    pub payload_summary: Value,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub completed_at: Option<Instant>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PayrollPushResult {
    pub success: bool,
    pub synced: i64,
    pub message: String,
    pub log: PayrollSyncLog,
}

#[derive(Debug, Deserialize, Default)]
pub struct TemplateInput {
    pub name: Option<String>,
    pub columns: Option<Value>,
    pub grouping: Option<String>,
    pub filters: Option<Value>,
    pub format: Option<String>,
    pub delimiter: Option<String>,
    pub is_default: Option<bool>,
}

fn columns_from(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn template_from_row(x: &Row) -> twb_core::rusqlite::Result<PayrollTemplate> {
    let columns_text: String = x.get(2)?;
    let filters_text: Option<String> = x.get(4)?;
    Ok(PayrollTemplate {
        id: x.get(0)?,
        name: x.get(1)?,
        columns: serde_json::from_str(&columns_text).unwrap_or_default(),
        grouping: x.get(3)?,
        filters: filters_text
            .as_deref()
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_else(|| json!({})),
        format: x.get(5)?,
        delimiter: x.get(6)?,
        is_default: x.get(7)?,
        is_builtin: x.get(8)?,
        created_at: x.get(9)?,
        updated_at: x.get(10)?,
    })
}

const TEMPLATE_COLUMNS: &str = "id, name, columns, grouping, filters, format, delimiter, is_default, is_builtin, created_at, updated_at";

pub fn ensure_builtin_defaults(tx: &Tx) -> Result<()> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM payroll_export_templates WHERE name = 'Generic Payroll'",
            [],
            |x| x.get(0),
        )
        .optional()?;
    if existing.is_some() {
        return Ok(());
    }
    let any_default: Option<i64> = tx
        .query_row(
            "SELECT id FROM payroll_export_templates WHERE is_default = 1 LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()?;
    if any_default.is_none() {
        let now = tx.now();
        tx.execute(
            "INSERT INTO payroll_export_templates (name, columns, grouping, filters, format, delimiter,
                 is_default, is_builtin, created_at, updated_at)
             VALUES ('Generic Payroll', ?1, 'week', '{}', 'csv', ',', 1, 1, ?2, ?2)",
            params![json!(DEFAULT_COLUMNS).to_string(), now],
        )?;
    }
    Ok(())
}

fn find(r: &Reader, id: i64) -> Result<Option<PayrollTemplate>> {
    Ok(r.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM payroll_export_templates WHERE id = ?1"),
        [id],
        template_from_row,
    )
    .optional()?)
}

pub fn list(r: &Reader) -> Result<Vec<PayrollTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM payroll_export_templates ORDER BY name COLLATE NOCASE"
    ))?;
    let rows = q.query_map([], template_from_row)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn check_grouping(value: Option<&str>, fallback: &str) -> String {
    let chosen = value.unwrap_or(fallback).trim().to_ascii_lowercase();
    if GROUPINGS.contains(&chosen.as_str()) {
        chosen
    } else {
        fallback.to_owned()
    }
}

fn check_format(value: Option<&str>, fallback: &str) -> String {
    let chosen = value.unwrap_or(fallback).trim().to_ascii_lowercase();
    if FORMATS.contains(&chosen.as_str()) {
        chosen
    } else {
        fallback.to_owned()
    }
}

pub fn create(tx: &Tx, input: &TemplateInput) -> Result<PayrollTemplate> {
    let name = input.name.as_deref().unwrap_or("").trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "Name is required"));
    }
    let taken: Option<i64> = tx
        .query_row(
            "SELECT id FROM payroll_export_templates WHERE name = ?1",
            [&name],
            |x| x.get(0),
        )
        .optional()?;
    if taken.is_some() {
        return Err(Error::field(
            "name",
            "A template with this name already exists",
        ));
    }
    let grouping = check_grouping(input.grouping.as_deref(), "week");
    let format = check_format(input.format.as_deref(), "csv");
    let delimiter = input
        .delimiter
        .as_deref()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .unwrap_or(",")
        .chars()
        .take(2)
        .collect::<String>();
    let mut columns = columns_from(input.columns.as_ref());
    if columns.is_empty() {
        columns = DEFAULT_COLUMNS.iter().map(|c| (*c).to_owned()).collect();
    }
    let filters = input.filters.clone().unwrap_or_else(|| json!({}));
    let is_default = input.is_default.unwrap_or(false);
    let now = tx.now();
    if is_default {
        tx.execute("UPDATE payroll_export_templates SET is_default = 0", [])?;
    }
    tx.execute(
        "INSERT INTO payroll_export_templates (name, columns, grouping, filters, format, delimiter,
             is_default, is_builtin, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?8)",
        params![
            name,
            json!(columns).to_string(),
            grouping,
            filters.to_string(),
            format,
            delimiter,
            is_default,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let template = find(tx, id)?.ok_or_else(|| Error::internal("template vanished"))?;
    tx.log(Change::created("payroll_template", id, &template.name).after(&template))?;
    Ok(template)
}

pub fn edit(tx: &Tx, id: i64, input: &TemplateInput) -> Result<PayrollTemplate> {
    let old = find(tx, id)?.ok_or_else(|| Error::not_found("Payroll template not found"))?;
    let mut name = old.name.clone();
    if !old.is_builtin
        && let Some(raw) = input.name.as_deref()
    {
        let clean = raw.trim();
        if !clean.is_empty() {
            let taken: Option<i64> = tx
                .query_row(
                    "SELECT id FROM payroll_export_templates WHERE name = ?1 AND id <> ?2",
                    params![clean, id],
                    |x| x.get(0),
                )
                .optional()?;
            if taken.is_some() {
                return Err(Error::field(
                    "name",
                    "A template with this name already exists",
                ));
            }
            name = clean.to_owned();
        }
    }
    let grouping = match input.grouping.as_deref() {
        Some(g) if GROUPINGS.contains(&g.trim().to_ascii_lowercase().as_str()) => {
            g.trim().to_ascii_lowercase()
        }
        _ => old.grouping.clone(),
    };
    let format = match input.format.as_deref() {
        Some(f) if FORMATS.contains(&f.trim().to_ascii_lowercase().as_str()) => {
            f.trim().to_ascii_lowercase()
        }
        _ => old.format.clone(),
    };
    let delimiter = input
        .delimiter
        .as_deref()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(|d| d.chars().take(2).collect())
        .unwrap_or_else(|| old.delimiter.clone());
    let new_columns = columns_from(input.columns.as_ref());
    let columns = if new_columns.is_empty() {
        old.columns.clone()
    } else {
        new_columns
    };
    let filters = input.filters.clone().unwrap_or_else(|| old.filters.clone());
    let make_default = input.is_default.unwrap_or(false);
    let now = tx.now();
    if make_default {
        tx.execute("UPDATE payroll_export_templates SET is_default = 0", [])?;
    }
    tx.execute(
        "UPDATE payroll_export_templates SET name = ?2, columns = ?3, grouping = ?4, filters = ?5,
             format = ?6, delimiter = ?7, is_default = ?8, updated_at = ?9 WHERE id = ?1",
        params![
            id,
            name,
            json!(columns).to_string(),
            grouping,
            filters.to_string(),
            format,
            delimiter,
            if make_default { true } else { old.is_default },
            now
        ],
    )?;
    let template = find(tx, id)?.ok_or_else(|| Error::internal("template vanished"))?;
    tx.log(
        Change::updated("payroll_template", id, &template.name)
            .before(&old)
            .after(&template),
    )?;
    Ok(template)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = find(tx, id)?.ok_or_else(|| Error::not_found("Payroll template not found"))?;
    if old.is_builtin {
        return Err(Error::conflict("Cannot delete built-in templates"));
    }
    tx.execute("DELETE FROM payroll_export_templates WHERE id = ?1", [id])?;
    tx.log(Change::deleted("payroll_template", id, &old.name).before(&old))?;
    if old.is_default {
        ensure_builtin_defaults(tx)?;
        tx.execute(
            "UPDATE payroll_export_templates SET is_default = 1 WHERE name = 'Generic Payroll'",
            [],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------- batch and push

#[derive(Debug, Clone, Serialize)]
pub struct BatchEmployee {
    pub user_id: i64,
    pub employee_id: String,
    pub email: Option<String>,
    pub name: String,
    pub hours: Dec4,
    pub job_worked: Value,
    #[serde(rename = "workerID")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    #[serde(rename = "payInputs")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_inputs: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PayrollBatch {
    pub period_start: Date,
    pub period_end: Date,
    pub employees: Vec<BatchEmployee>,
    pub employee_count: i64,
    pub hours_total: Dec4,
}

pub fn build_batch(r: &Reader, period_start: Date, period_end: Date) -> Result<PayrollBatch> {
    let mut q = r.prepare(
        "SELECT t.user_id, coalesce(u.full_name, u.username, '') , u.email, coalesce(sum(t.duration_seconds), 0)
         FROM time_entries t JOIN users u ON u.id = t.user_id
         WHERE t.end_time IS NOT NULL AND t.work_date BETWEEN ?1 AND ?2
         GROUP BY t.user_id ORDER BY t.user_id",
    )?;
    let rows = q.query_map(params![period_start, period_end], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, Option<String>>(2)?,
            x.get::<_, i64>(3)?,
        ))
    })?;
    let mut employees = Vec::new();
    let mut total_seconds = 0i64;
    for row in rows {
        let (user_id, name, email, seconds) = row?;
        let hours = Dec4::hours_from_seconds(seconds)?.round_to(2)?;
        total_seconds += seconds;
        employees.push(BatchEmployee {
            user_id,
            employee_id: user_id.to_string(),
            email,
            name: if name.is_empty() {
                user_id.to_string()
            } else {
                name
            },
            hours,
            job_worked: json!({"hours": hours}),
            worker_id: Some(user_id.to_string()),
            pay_inputs: Some(json!([{"hoursQuantity": hours}])),
        });
    }
    let hours_total = Dec4::hours_from_seconds(total_seconds)?.round_to(2)?;
    Ok(PayrollBatch {
        period_start,
        period_end,
        employee_count: employees.len() as i64,
        employees,
        hours_total,
    })
}

fn log_from_row(x: &Row) -> twb_core::rusqlite::Result<PayrollSyncLog> {
    let summary: Option<String> = x.get(8)?;
    Ok(PayrollSyncLog {
        id: x.get(0)?,
        provider: x.get(1)?,
        integration_id: x.get(2)?,
        period_start: x.get(3)?,
        period_end: x.get(4)?,
        status: x.get(5)?,
        employee_count: x.get(6)?,
        hours_total: x.get(7)?,
        payload_summary: summary
            .as_deref()
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_else(|| json!({})),
        external_batch_id: x.get(9)?,
        error_message: x.get(10)?,
        created_by: x.get(11)?,
        created_at: x.get(12)?,
        completed_at: x.get(13)?,
    })
}

const LOG_COLUMNS: &str = "id, provider, integration_id, period_start, period_end, status, employee_count,
    hours_total, payload_summary, external_batch_id, error_message, created_by, created_at, completed_at";

fn find_log(r: &Reader, id: i64) -> Result<PayrollSyncLog> {
    r.query_row(
        &format!("SELECT {LOG_COLUMNS} FROM payroll_sync_logs WHERE id = ?1"),
        [id],
        log_from_row,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Payroll sync log not found"))
}

pub fn logs(r: &Reader, limit: i64) -> Result<Vec<PayrollSyncLog>> {
    let mut q = r.prepare(&format!(
        "SELECT {LOG_COLUMNS} FROM payroll_sync_logs ORDER BY created_at DESC, id DESC LIMIT ?1"
    ))?;
    let rows = q.query_map([limit], log_from_row)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

#[allow(clippy::too_many_arguments)]
pub async fn push_period(
    app: &App,
    provider: &str,
    integration: &Integration,
    creds: Option<&Credentials>,
    period_start: Option<Date>,
    period_end: Option<Date>,
    created_by: Option<i64>,
    confirm: bool,
) -> Result<PayrollPushResult> {
    let today = app.read(|r| r.today()).await?;
    let end = period_end.unwrap_or(today);
    let start = period_start.unwrap_or_else(|| end.add_days(-13));
    if start > end {
        return Err(Error::field(
            "start_date",
            "The start date must be before the end date.",
        ));
    }
    let batch = app.read(move |r| build_batch(r, start, end)).await?;
    let payload_summary = json!({
        "employees": batch.employees.iter().map(|e| json!({"user_id": e.user_id, "hours": e.hours})).collect::<Vec<_>>()
    });
    let integration_id = integration.id;
    let provider_c = provider.to_owned();
    let start_c = start;
    let end_c = end;
    let summary_c = payload_summary.clone();
    let employee_count = batch.employee_count;
    let hours_total = batch.hours_total;
    let log_id = app
        .write(move |tx| {
            // Ask before a second push of the same provider and period. The pending log is the
            // mark saved before the call, so a second click or a crash cannot make two payrolls
            // without a clear yes.
            let existing: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, status FROM payroll_sync_logs
                     WHERE provider = ?1 AND period_start = ?2 AND period_end = ?3
                       AND status IN ('success', 'pending')
                     ORDER BY id DESC LIMIT 1",
                    params![provider_c, start_c, end_c],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
            if existing.is_some() && !confirm {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::CONFLICT,
                    "payroll_already_pushed",
                    "A payroll for this period was already pushed. Send it again only if you are sure.",
                ));
            }
            let now = tx.now();
            tx.execute(
                "INSERT INTO payroll_sync_logs (provider, integration_id, period_start, period_end, status,
                     employee_count, hours_total, payload_summary, created_by, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'pending', ?5, ?6, ?7, ?8, ?9)",
                params![
                    provider_c,
                    integration_id,
                    start_c,
                    end_c,
                    employee_count,
                    hours_total,
                    summary_c.to_string(),
                    created_by,
                    now
                ],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await?;

    let push = async {
        let token = providers::access_token(app, integration, creds).await?;
        match provider {
            "gusto" => {
                let company = match integration
                    .config
                    .get("company_uuid")
                    .and_then(Value::as_str)
                {
                    Some(c) if !c.trim().is_empty() => c.trim().to_owned(),
                    _ => return Err(Error::invalid("Missing token or company_uuid")),
                };
                let version = integration
                    .config
                    .get("api_version")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("2026-12-01")
                    .to_owned();
                let mapping = integration
                    .config
                    .get("employee_mapping")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let mut employee_uuids: Vec<String> = Vec::new();
                let mut compensations: Vec<Value> = Vec::new();
                for employee in &batch.employees {
                    let entry = mapping
                        .get(&employee.user_id.to_string())
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            Error::invalid(format!(
                                "Missing Gusto employee mapping for user {}",
                                employee.user_id
                            ))
                        })?;
                    let employee_uuid = entry
                        .get("employee_uuid")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            Error::invalid(format!(
                                "Missing Gusto employee_uuid for user {}",
                                employee.user_id
                            ))
                        })?
                        .to_owned();
                    let job_uuid = entry
                        .get("job_uuid")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            Error::invalid(format!(
                                "Missing Gusto job_uuid for user {}",
                                employee.user_id
                            ))
                        })?
                        .to_owned();
                    employee_uuids.push(employee_uuid.clone());
                    compensations.push(json!({
                        "employee_uuid": employee_uuid,
                        "job_uuid": job_uuid,
                        "hourly_compensations": [{
                            "name": "Regular Hours",
                            "hours": employee.hours.to_string(),
                            "job_uuid": job_uuid,
                        }],
                    }));
                }
                let create_payload = json!({
                    "off_cycle": true,
                    "off_cycle_reason": "Correction",
                    "start_date": batch.period_start.to_string(),
                    "end_date": batch.period_end.to_string(),
                    "employee_uuids": employee_uuids,
                });
                let req = http::Request::post(format!(
                    "https://api.gusto.com/v1/companies/{company}/payrolls"
                ))
                .header("authorization", format!("Bearer {token}"))
                .header("x-gusto-api-version", version.clone())
                .header("accept", "application/json")
                .json(&create_payload)?;
                let reply = providers::send(app, req).await?;
                if reply.status != 200 && reply.status != 201 {
                    return Err(Error::invalid(format!(
                        "HTTP {}: {}",
                        reply.status,
                        reply.text().chars().take(300).collect::<String>()
                    )));
                }
                let data: Value = reply.json().unwrap_or(Value::Null);
                let payroll_id = providers::json_text(&data, "uuid")
                    .or_else(|| providers::json_text(&data, "payroll_uuid"))
                    .or_else(|| providers::json_text(&data, "id"))
                    .ok_or_else(|| Error::invalid("Gusto payroll reply has no uuid"))?;
                let update_payload = json!({"employee_compensations": compensations});
                let req = http::Request::new(
                    http::Method::PUT,
                    format!("https://api.gusto.com/v1/companies/{company}/payrolls/{payroll_id}"),
                )
                .header("authorization", format!("Bearer {token}"))
                .header("x-gusto-api-version", version)
                .header("accept", "application/json")
                .json(&update_payload)?;
                let reply = providers::send(app, req).await?;
                if reply.status != 200 && reply.status != 201 {
                    return Err(Error::invalid(format!(
                        "HTTP {}: {}",
                        reply.status,
                        reply.text().chars().take(300).collect::<String>()
                    )));
                }
                Ok(Some(payroll_id))
            }
            "adp" => {
                let group = integration
                    .config
                    .get("payroll_group_code")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("DEFAULT")
                    .to_owned();
                let job_id = integration
                    .config
                    .get("payroll_processing_job_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| Error::invalid("Missing ADP payroll_processing_job_id"))?
                    .to_owned();
                let mapping = integration
                    .config
                    .get("employee_mapping")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let mut payees: Vec<Value> = Vec::new();
                for employee in &batch.employees {
                    let entry = mapping
                        .get(&employee.user_id.to_string())
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            Error::invalid(format!(
                                "Missing ADP employee mapping for user {}",
                                employee.user_id
                            ))
                        })?;
                    let associate_oid = entry
                        .get("associate_oid")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            Error::invalid(format!(
                                "Missing ADP associate_oid for user {}",
                                employee.user_id
                            ))
                        })?
                        .to_owned();
                    let file_number = entry
                        .get("payroll_file_number")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("1")
                        .to_owned();
                    payees.push(json!({
                        "associateOID": associate_oid,
                        "payNumber": "1",
                        "payrollProfilePayInputs": [{
                            "payrollFileNumber": file_number,
                            "payInputs": [{
                                "payAllocation": {
                                    "allocationID": "1",
                                    "allocationTypeCode": {"codeValue": "ALNUM"},
                                },
                                "earningInputs": [{
                                    "earningCode": {"codeValue": "REG"},
                                    "modifierCode": {"codeValue": "1"},
                                    "numberOfHours": employee.hours,
                                }],
                            }],
                        }],
                    }));
                }
                let payload = json!({"events": [{"data": {
                    "eventContext": {
                        "payrollGroupCode": {"codeValue": group},
                        "payrollProcessingJobID": job_id,
                    },
                    "transform": {"payDataInput": {"payeePayInputs": payees}},
                }}]});
                let req =
                    http::Request::post("https://api.adp.com/events/payroll/v1/pay-data-input.add")
                        .header("authorization", format!("Bearer {token}"))
                        .header("accept", "application/json")
                        .json(&payload)?;
                let reply = providers::send(app, req).await?;
                if matches!(reply.status, 200..=202) {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    let id = data
                        .pointer("/events/0/eventID")
                        .or_else(|| data.pointer("/events/0/eventId"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    Ok(Some(id))
                } else {
                    Err(Error::invalid(format!(
                        "HTTP {}: {}",
                        reply.status,
                        reply.text().chars().take(300).collect::<String>()
                    )))
                }
            }
            other => Err(Error::invalid(format!("Unknown payroll provider: {other}"))),
        }
    }
    .await;

    let (success, external_batch_id, error_message) = match push {
        Ok(id) => (true, id, None),
        Err(e) => (false, None, Some(e.message)),
    };
    let log = app
        .write(move |tx| {
            let now = tx.now();
            tx.execute(
                "UPDATE payroll_sync_logs SET status = ?2, external_batch_id = ?3, error_message = ?4,
                     completed_at = ?5 WHERE id = ?1",
                params![
                    log_id,
                    if success { "success" } else { "failed" },
                    external_batch_id,
                    error_message,
                    now
                ],
            )?;
            find_log(tx, log_id)
        })
        .await?;
    Ok(PayrollPushResult {
        success,
        synced: if success { batch.employee_count } else { 0 },
        message: log
            .error_message
            .clone()
            .unwrap_or_else(|| log.status.clone()),
        log,
    })
}

/// `sync_data` of the Gusto and ADP connectors (old `PayrollSyncService.push_period`).
pub async fn sync_push(
    app: &App,
    provider: &str,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    match push_period(app, provider, integration, creds, None, None, None, false).await {
        Ok(result) => SyncResult {
            success: result.success,
            message: result.message,
            synced_count: result.synced,
            synced_items: Some(result.synced),
            errors: Vec::new(),
            ..SyncResult::default()
        },
        Err(e) => SyncResult::failed(e.message),
    }
}

pub fn test_result(result: &TestResult) -> TestResult {
    result.clone()
}
