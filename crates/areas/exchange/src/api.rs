//! The doors of the exchange area: import/export history, full and filtered data exports, the
//! detailed time export, report exports, payroll and labor-compliance exports, CSV/Excel/Toggl
//! imports and the undo of a load.

use std::collections::BTreeMap;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::{FromRequest, Request};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::{
    Audience, Ctx, Date, Error, Json, ListQuery, Path, Query, Result, Upload, User, files, http,
};

use crate::exports;
use crate::history::{self, ExportRecord, ImportRecord};
use crate::imports::{self, ImportSummary, LoadReply, PreviewReply};
use crate::reports;
use crate::rules;
use crate::sheet;

// ---------------------------------------------------------------------------
// Reply and request types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ExportCreated {
    pub success: bool,
    pub export_id: i64,
    pub filename: String,
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct FieldInfo {
    pub key: String,
    pub label: String,
    pub required: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TypeInfo {
    pub key: String,
    pub label: String,
    pub fields: Vec<FieldInfo>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct InspectReply {
    pub upload_id: String,
    pub file_name: String,
    pub row_count: i64,
    pub columns: Vec<String>,
    pub sample: Vec<Vec<String>>,
    pub import_type: Option<String>,
    pub types: Vec<TypeInfo>,
    pub fields: Vec<FieldInfo>,
    pub mapping: BTreeMap<String, Option<usize>>,
}

type GdprBuilt = (Value, Vec<(&'static str, Vec<Value>)>, String, char);

#[derive(Debug, Deserialize)]
pub struct PreviewInput {
    upload_id: String,
    import_type: String,
    #[serde(default)]
    mapping: Value,
    #[serde(default)]
    skip_duplicates: Option<bool>,
    #[serde(default)]
    duplicate_fields: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct LoadInput {
    upload_id: String,
    import_type: String,
    #[serde(default)]
    mapping: Value,
    #[serde(default)]
    skip_duplicates: Option<bool>,
    #[serde(default)]
    duplicate_fields: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub struct GdpInput {
    #[serde(default)]
    format: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FilteredInput {
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    filters: Value,
}

#[derive(Debug, Deserialize)]
pub struct TogglInput {
    #[serde(default)]
    api_token: Option<String>,
    #[serde(default)]
    workspace_id: Option<Value>,
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    end_date: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ClientsImportQuery {
    skip_duplicates: Option<String>,
    duplicate_detection_fields: Option<String>,
}

// ---------------------------------------------------------------------------
// Permissions and helpers
// ---------------------------------------------------------------------------

fn can_import(user: &User, import_type: &str) -> bool {
    if user.is_admin {
        return true;
    }
    match import_type {
        "clients" => user.can("create_clients"),
        "projects" => user.can("create_projects"),
        "tasks" => user.can("create_tasks"),
        "people" => user.can("create_users"),
        "hours" => user.can("create_time_entries"),
        "expenses" => true,
        _ => false,
    }
}

fn duplicate_fields(value: Option<&Value>) -> Option<Vec<String>> {
    match value? {
        Value::String(text) => {
            let list: Vec<String> = text
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            (!list.is_empty()).then_some(list)
        }
        Value::Array(list) => {
            let out: Vec<String> = list
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

fn options(skip_duplicates: Option<bool>, fields: Option<Value>) -> imports::Options {
    imports::Options {
        skip_duplicates: skip_duplicates.unwrap_or(true),
        duplicate_fields: duplicate_fields(fields.as_ref()),
    }
}

fn type_info(key: &str, label: &str) -> TypeInfo {
    TypeInfo {
        key: key.to_owned(),
        label: label.to_owned(),
        fields: field_infos(key),
    }
}

fn field_infos(import_type: &str) -> Vec<FieldInfo> {
    imports::fields(import_type)
        .unwrap_or(&[])
        .iter()
        .map(|def| FieldInfo {
            key: def.key.to_owned(),
            label: def.label.to_owned(),
            required: def.required,
            kind: def.kind.as_str().to_owned(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// History and download
// ---------------------------------------------------------------------------

pub async fn exports_history(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = c
        .read(move |r| history::export_page(r, &user, &query))
        .await?;
    Ok(Json(page.also_as("exports")?))
}

pub async fn export_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<ExportRecord>> {
    let user = c.user()?;
    let record = c
        .read(move |r| history::visible_export(r, &user, id))
        .await?;
    Ok(Json(record))
}

pub async fn export_download(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let record = c
        .read(move |r| history::visible_export(r, &user, id))
        .await?;
    if record.status != "completed" {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "export_not_ready",
            "Export is not ready yet",
        ));
    }
    if record.is_expired {
        return Err(Error::new(
            StatusCode::GONE,
            "export_expired",
            "Export has expired",
        ));
    }
    let Some(path) = record.file_path.clone() else {
        return Err(Error::not_found("Export file not found"));
    };
    let bytes = match history::read_export_file(&c.app, &path).await {
        Ok(bytes) => bytes,
        Err(_) => return Err(Error::not_found("Export file not found")),
    };
    let filename = history::export_filename(&record.export_type, record.id, &record.export_format);
    files::download(bytes, &filename)
}

pub async fn imports_history(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = c
        .read(move |r| history::import_page(r, &user, &query))
        .await?;
    Ok(Json(page.also_as("imports")?))
}

pub async fn import_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<ImportRecord>> {
    let user = c.user()?;
    let record = c
        .read(move |r| history::visible_import(r, &user, id))
        .await?;
    Ok(Json(record))
}

// ---------------------------------------------------------------------------
// Templates
// ---------------------------------------------------------------------------

pub async fn template_time_entries(c: Ctx) -> Result<Response> {
    let _user = c.user()?;
    let text = "project_name,client_name,task_name,start_time,end_time,duration_hours,notes,tags,billable\r\n\
Example Project,Example Client,Example Task,2026-01-05 09:00:00,2026-01-05 10:30:00,1.5,Meeting with client,meeting;client,true\r\n\
Another Project,Another Client,,2026-01-05 14:00:00,2026-01-05 16:00:00,2.0,Development work,dev;coding,true\r\n";
    files::download(text.as_bytes().to_vec(), "timewillbill_import_template.csv")
}

pub async fn template_clients(c: Ctx) -> Result<Response> {
    let _user = c.user()?;
    let text = "name,description,contact_person,email,phone,address,default_hourly_rate,status,prepaid_hours_monthly,prepaid_reset_day,custom_field_erp_id,custom_field_debtor_number,contact_1_first_name,contact_1_last_name,contact_1_email,contact_1_phone,contact_1_title,contact_1_role,contact_1_is_primary,contact_2_first_name,contact_2_last_name,contact_2_email,contact_2_phone,contact_2_title,contact_2_role,contact_2_is_primary\r\n\
Example Client,Client description,Alex Example,alex@example.test,+1000000000,1 Example Street,100.00,active,40.00,1,ERP123,DEBT456,Alex,Example,alex@example.test,+1000000000,Manager,primary,true,Sam,Sample,sam@example.test,+1000000001,Assistant,contact,false\r\n\
Another Client,Another description,,info@another.test,+1000000002,2 Sample Road,150.00,active,,1,ERP789,DEBT789,Robin,Sample,robin@another.test,+1000000003,Director,primary,true,,,,\r\n";
    files::download(
        text.as_bytes().to_vec(),
        "timewillbill_clients_import_template.csv",
    )
}

// ---------------------------------------------------------------------------
// Full and filtered exports
// ---------------------------------------------------------------------------

pub async fn export_gdpr(c: Ctx, Json(input): Json<GdpInput>) -> Result<Json<ExportCreated>> {
    let user = c.user()?;
    let format = input.format.unwrap_or_else(|| "json".to_owned());
    if format != "json" && format != "zip" {
        return Err(Error::invalid("Invalid format. Use \"json\" or \"zip\""));
    }
    let id = {
        let user = user.clone();
        let format = format.clone();
        c.write(move |tx| {
            let id = history::create_export(tx, &user, "gdpr", &format, None)?;
            history::start_export(tx, id)?;
            Ok(id)
        })
        .await?
    };
    let built: Result<GdprBuilt> = {
        let user = user.clone();
        c.read(move |r| {
            let tz = r.office_zone()?;
            let (data, lists) = exports::gdpr_data(r, &user, tz)?;
            let stamp = r.now().local(tz).format("%Y%m%d_%H%M%S").to_string();
            let delimiter = r
                .setting::<String>("export_delimiter")?
                .chars()
                .next()
                .unwrap_or(',');
            Ok((
                data,
                lists,
                format!("gdpr_export_{}_{stamp}", user.username),
                delimiter,
            ))
        })
        .await
    };
    let (data, lists, base_name, delimiter) = match built {
        Ok(v) => v,
        Err(e) => {
            let message = e.message.clone();
            let _ = c
                .write(move |tx| {
                    history::mark_failed_quietly(tx, id, &message);
                    Ok(())
                })
                .await;
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export_failed",
                "Export failed. Please try again.",
            ));
        }
    };
    let bytes = match exports::gdpr_bytes(&data, &lists, &format, &base_name, delimiter) {
        Ok(bytes) => bytes,
        Err(e) => {
            let message = e.message.clone();
            let _ = c
                .write(move |tx| {
                    history::mark_failed_quietly(tx, id, &message);
                    Ok(())
                })
                .await;
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export_failed",
                "Export failed. Please try again.",
            ));
        }
    };
    let count = exports::gdpr_record_count(&data);
    let stored = history::store_export_file(&c.app, "gdpr", id, &format, bytes).await;
    let (path, filename, size) = match stored {
        Ok(v) => v,
        Err(e) => {
            let message = e.message.clone();
            let _ = c
                .write(move |tx| {
                    history::mark_failed_quietly(tx, id, &message);
                    Ok(())
                })
                .await;
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export_failed",
                "Export failed. Please try again.",
            ));
        }
    };
    let user_id = user.id;
    c.write(move |tx| {
        history::complete_export(tx, id, &path, size, count)?;
        tx.event_for(
            "export.completed",
            json!({"id": id, "export_type": "gdpr", "user_id": user_id}),
            &Audience::new().user(user_id),
        )
    })
    .await?;
    Ok(Json(ExportCreated {
        success: true,
        export_id: id,
        filename,
        download_url: format!("/api/v1/exports/{id}/download"),
    }))
}

pub async fn export_filtered(
    c: Ctx,
    Json(input): Json<FilteredInput>,
) -> Result<Json<ExportCreated>> {
    let user = c.user()?;
    let format = input.format.unwrap_or_else(|| "json".to_owned());
    if format != "json" && format != "csv" {
        return Err(Error::invalid("Invalid format. Use \"json\" or \"csv\""));
    }
    let filters = if input.filters.is_object() {
        input.filters
    } else {
        json!({})
    };
    let id = {
        let user = user.clone();
        let format = format.clone();
        let filters = filters.clone();
        c.write(move |tx| {
            let id = history::create_export(tx, &user, "filtered", &format, Some(filters))?;
            history::start_export(tx, id)?;
            Ok(id)
        })
        .await?
    };
    let built: Result<(Vec<u8>, i64)> = {
        let user = user.clone();
        let format = format.clone();
        let filters = filters.clone();
        c.read(move |r| {
            let (data, time_entries) = exports::filtered_data(r, &user, &filters)?;
            let delimiter = r
                .setting::<String>("export_delimiter")?
                .chars()
                .next()
                .unwrap_or(',');
            let count = data
                .as_object()
                .map(|m| {
                    m.values()
                        .map(|v| match v {
                            Value::Array(a) => a.len() as i64,
                            _ => 1,
                        })
                        .sum()
                })
                .unwrap_or(0);
            let bytes = if format == "csv" {
                exports::filtered_csv(&time_entries, delimiter).into_bytes()
            } else {
                serde_json::to_vec_pretty(&data)?
            };
            Ok((bytes, count))
        })
        .await
    };
    let (bytes, count) = match built {
        Ok(v) => v,
        Err(e) => {
            let message = e.message.clone();
            let _ = c
                .write(move |tx| {
                    history::mark_failed_quietly(tx, id, &message);
                    Ok(())
                })
                .await;
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export_failed",
                "Export failed. Please try again.",
            ));
        }
    };
    let bytes = if bytes.is_empty() {
        b"\n".to_vec()
    } else {
        bytes
    };
    let stored = history::store_export_file(&c.app, "filtered", id, &format, bytes).await;
    let (path, filename, size) = match stored {
        Ok(v) => v,
        Err(_) => {
            let _ = c
                .write(move |tx| {
                    history::mark_failed_quietly(tx, id, "The file could not be stored.");
                    Ok(())
                })
                .await;
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "export_failed",
                "Export failed. Please try again.",
            ));
        }
    };
    let user_id = user.id;
    c.write(move |tx| {
        history::complete_export(tx, id, &path, size, count)?;
        tx.event_for(
            "export.completed",
            json!({"id": id, "export_type": "filtered", "user_id": user_id}),
            &Audience::new().user(user_id),
        )
    })
    .await?;
    Ok(Json(ExportCreated {
        success: true,
        export_id: id,
        filename,
        download_url: format!("/api/v1/exports/{id}/download"),
    }))
}

// ---------------------------------------------------------------------------
// Detailed time export and report exports
// ---------------------------------------------------------------------------

pub async fn export_time_entries(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = {
        let user = user.clone();
        c.read(move |r| exports::time_export(r, &user, &query))
            .await?
    };
    let _ = user;
    // The price columns are hidden inside `download` for people who may not see them.
    let user = c.user()?;
    export
        .table
        .download(&user, export.format, &export.name, export.delimiter)
}

fn report_download(export: reports::ReportExport) -> Result<Response> {
    files::download(export.bytes, &export.filename)
}

pub async fn export_project_report(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = c
        .read(move |r| reports::project_report(r, &user, &query))
        .await?;
    report_download(export)
}

pub async fn export_user_report(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = c
        .read(move |r| reports::user_report(r, &user, &query))
        .await?;
    report_download(export)
}

pub async fn export_task_report(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = c
        .read(move |r| reports::task_report(r, &user, &query))
        .await?;
    report_download(export)
}

pub async fn export_unpaid_hours(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = c
        .read(move |r| reports::unpaid_hours(r, &user, &query))
        .await?;
    report_download(export)
}

pub async fn export_profit(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = c
        .read(move |r| reports::profit_report(r, &user, &query))
        .await?;
    report_download(export)
}

pub async fn export_summary_pdf(c: Ctx) -> Result<Response> {
    let user = c.user()?;
    let (bytes, day) = {
        let user = user.clone();
        c.read(move |r| {
            let bytes = exports::summary_pdf(r, &user)?;
            let day = r.today()?.format("%Y%m%d");
            Ok((bytes, day))
        })
        .await?
    };
    files::download(bytes, &format!("summary_report_{day}.pdf"))
}

pub async fn export_payroll(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let export = c.read(move |r| reports::payroll(r, &user, &query)).await?;
    report_download(export)
}

pub async fn export_audit_events(
    c: Ctx,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let start = query
        .get("start_date")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .and_then(|s| Date::parse(&s).ok());
    let end = query
        .get("end_date")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .and_then(|s| Date::parse(&s).ok());
    let user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    let bytes = c
        .read(move |r| reports::audit_events_csv(r, &user, start, end, user_id))
        .await?;
    files::download(bytes, "compliance_audit_events.csv")
}

// ---------------------------------------------------------------------------
// Labor compliance
// ---------------------------------------------------------------------------

pub async fn labor_presets(c: Ctx) -> Result<Json<Value>> {
    let _user = c.user()?;
    Ok(Json(reports::labor_presets()))
}

pub async fn labor_preset(
    c: Ctx,
    Path(preset_id): Path<String>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let user = c.user()?;
    let (start, end) = rules::required_range(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
    )?;
    let mut user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    if !user.is_admin {
        if let Some(uid) = user_id
            && uid != user.id
        {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Access denied",
            ));
        }
        user_id = Some(user.id);
    }
    let threshold: Option<String> = query.get("weekly_threshold").cloned();
    let overages_only =
        rules::flag(query.get("overages_only").map(String::as_str), Some(false)).unwrap_or(false);
    let format = query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "json".to_owned());
    let preset_for_read = preset_id.clone();
    let (tab, meta) = c
        .read(move |r| {
            reports::labor_export(
                r,
                &preset_for_read,
                start,
                end,
                user_id,
                threshold.as_deref(),
                overages_only,
            )
        })
        .await?;
    if format == "csv" {
        let bytes = if tab.rows.is_empty() {
            b"message\r\nNo records in range\r\n".to_vec()
        } else {
            tab.to_csv(',').into_bytes()
        };
        return files::download(bytes, &format!("{preset_id}_{start}_{end}.csv"));
    }
    let rows = tab.to_json_rows();
    let count = rows.len();
    Ok(Json(json!({"meta": meta, "rows": rows, "count": count})).into_response())
}

// ---------------------------------------------------------------------------
// Imports: wizard, old CSV, Toggl
// ---------------------------------------------------------------------------

pub async fn wizard_inspect(c: Ctx, upload: Upload) -> Result<Json<InspectReply>> {
    let user = c.user()?;
    let Some(file) = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first())
    else {
        return Err(Error::field("file", "No file provided"));
    };
    if file.name.trim().is_empty() {
        return Err(Error::field("file", "No file selected"));
    }
    let sheet = sheet::read_file(&file.name, &file.bytes)?;
    let requested = upload
        .fields
        .get("import_type")
        .or_else(|| upload.fields.get("type"))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(kind) = &requested {
        if imports::fields(kind).is_none() {
            return Err(Error::field("import_type", "Choose what to import."));
        }
        if !can_import(&user, kind) {
            return Err(Error::forbidden());
        }
    }
    let (guessed, mapping) = imports::guess(&sheet.headers);
    let chosen = requested.clone().or(guessed);
    let mapping = match &chosen {
        Some(kind) => imports::map_columns(kind, &sheet.headers),
        None => mapping,
    };
    let kind_name = file
        .name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let kind_name = if kind_name == "xlsx" || kind_name == "xlsm" {
        "xlsx"
    } else {
        "csv"
    };
    let upload_id = {
        let user = user.clone();
        let headers = sheet.headers.clone();
        let rows = sheet.rows.clone();
        let file_name = file.name.clone();
        let kind_name = kind_name.to_owned();
        c.write(move |tx| imports::store_upload(tx, &user, &file_name, &kind_name, &headers, &rows))
            .await?
    };
    let types: Vec<TypeInfo> = imports::TYPES
        .iter()
        .map(|(key, label)| type_info(key, label))
        .collect();
    let fields = chosen.as_deref().map(field_infos).unwrap_or_default();
    let sample: Vec<Vec<String>> = sheet.rows.iter().take(5).cloned().collect();
    // Price words are hidden by the base when a key is named like a price key, so mapping keys
    // carry a neutral ending; the request side takes both forms.
    let mapping = mapping
        .into_iter()
        .map(|(key, value)| (format!("{key}_column"), value))
        .collect();
    Ok(Json(InspectReply {
        upload_id,
        file_name: file.name.clone(),
        row_count: sheet.rows.len() as i64,
        columns: sheet.headers,
        sample,
        import_type: chosen,
        types,
        fields,
        mapping,
    }))
}

pub async fn wizard_preview(c: Ctx, Json(input): Json<PreviewInput>) -> Result<Json<PreviewReply>> {
    let user = c.user()?;
    let kind = input.import_type.trim().to_ascii_lowercase();
    if imports::fields(&kind).is_none() {
        return Err(Error::field("import_type", "Choose what to import."));
    }
    if !can_import(&user, &kind) {
        return Err(Error::forbidden());
    }
    let upload_id = input.upload_id.clone();
    let upload = {
        let user = user.clone();
        let upload_id = upload_id.clone();
        c.read(move |r| imports::read_upload(r, &user, &upload_id))
            .await?
    };
    let mapping = imports::mapping_from_value(&input.mapping, &upload.headers);
    let opts = options(input.skip_duplicates, input.duplicate_fields);
    let mut reply = {
        let user = user.clone();
        let upload_id = upload_id.clone();
        c.read(move |r| {
            let mut reply = imports::preview(r, &user, &upload, &kind, &mapping, &opts)?;
            reply.upload_id = upload_id;
            Ok(reply)
        })
        .await?
    };
    reply.upload_id = input.upload_id;
    Ok(Json(reply))
}

pub async fn wizard_load(c: Ctx, Json(input): Json<LoadInput>) -> Result<Json<LoadReply>> {
    let user = c.user()?;
    let kind = input.import_type.trim().to_ascii_lowercase();
    if imports::fields(&kind).is_none() {
        return Err(Error::field("import_type", "Choose what to import."));
    }
    if !can_import(&user, &kind) {
        return Err(Error::forbidden());
    }
    let upload_id = input.upload_id.clone();
    let upload = {
        let user = user.clone();
        let upload_id = upload_id.clone();
        c.read(move |r| imports::read_upload(r, &user, &upload_id))
            .await?
    };
    let mapping = imports::mapping_from_value(&input.mapping, &upload.headers);
    let opts = options(input.skip_duplicates, input.duplicate_fields);
    let stored_type = kind.clone();
    c.write(move |tx| {
        imports::load_rows(
            tx,
            &user,
            &stored_type,
            &kind,
            &upload.file_name,
            &upload.headers,
            &upload.rows,
            &mapping,
            &opts,
        )
    })
    .await
    .map(Json)
}

pub async fn import_undo(c: Ctx, Path(id): Path<i64>) -> Result<Json<ImportRecord>> {
    let user = c.user()?;
    let record = c.write(move |tx| imports::undo(tx, &user, id)).await?;
    Ok(Json(record))
}

fn upload_body(c: &Ctx, upload: Upload) -> Result<(String, Vec<u8>)> {
    let _ = c;
    if let Some(file) = upload
        .files
        .iter()
        .find(|f| f.field == "file")
        .or_else(|| upload.files.first())
    {
        if file.name.trim().is_empty() {
            return Err(Error::field("file", "No file selected"));
        }
        return Ok((file.name.clone(), file.bytes.clone()));
    }
    for key in ["csv", "data"] {
        if let Some(text) = upload.fields.get(key) {
            return Ok(("upload.csv".to_owned(), text.as_bytes().to_vec()));
        }
    }
    Err(Error::field("file", "No file provided"))
}

pub async fn import_csv(c: Ctx, req: Request) -> Result<Json<LoadReply>> {
    let user = c.user()?;
    let content_type = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (name, bytes) = if content_type.starts_with("multipart/form-data") {
        let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
        upload_body(&c, upload)?
    } else {
        let raw = to_bytes(req.into_body(), 20 * 1024 * 1024)
            .await
            .map_err(|_| Error::invalid("The body could not be read."))?;
        if content_type.contains("json") {
            let input: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
            let text = input
                .get("csv")
                .or_else(|| input.get("data"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ("upload.csv".to_owned(), text.into_bytes())
        } else {
            ("upload.csv".to_owned(), raw.to_vec())
        }
    };
    if bytes.is_empty() {
        return Err(Error::invalid("No file provided"));
    }
    let sheet = sheet::read_file(&name, &bytes)?;
    let mapping = imports::map_columns("hours", &sheet.headers);
    let opts = imports::Options::default();
    let stored_type = "csv".to_owned();
    let source = name.clone();
    c.write(move |tx| {
        imports::load_rows(
            tx,
            &user,
            &stored_type,
            "hours",
            &source,
            &sheet.headers,
            &sheet.rows,
            &mapping,
            &opts,
        )
    })
    .await
    .map(Json)
}

pub async fn import_clients_csv(
    c: Ctx,
    Query(query): Query<ClientsImportQuery>,
    upload: Upload,
) -> Result<Json<LoadReply>> {
    let user = c.user()?;
    let (name, bytes) = upload_body(&c, upload)?;
    if bytes.is_empty() {
        return Err(Error::invalid("File is empty"));
    }
    let sheet = sheet::read_file(&name, &bytes)?;
    let mapping = imports::map_columns("clients", &sheet.headers);
    let skip = query
        .skip_duplicates
        .as_deref()
        .map(|s| !s.trim().eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    let duplicate_fields = query
        .duplicate_detection_fields
        .as_deref()
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty());
    let opts = imports::Options {
        skip_duplicates: skip,
        duplicate_fields,
    };
    let stored_type = "csv_clients".to_owned();
    let source = name.clone();
    c.write(move |tx| {
        imports::load_rows(
            tx,
            &user,
            &stored_type,
            "clients",
            &source,
            &sheet.headers,
            &sheet.rows,
            &mapping,
            &opts,
        )
    })
    .await
    .map(Json)
}

const TOGGL_BASE: &str = "https://api.track.toggl.com/api/v9";

fn toggl_auth(token: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{token}:api_token"));
    format!("Basic {encoded}")
}

pub async fn import_toggl(c: Ctx, Json(input): Json<TogglInput>) -> Result<Json<LoadReply>> {
    let user = c.user()?;
    let (Some(token), Some(workspace_raw), Some(start_raw), Some(end_raw)) = (
        input
            .api_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        input.workspace_id.as_ref(),
        input
            .start_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        input
            .end_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    ) else {
        return Err(Error::invalid("Missing required fields"));
    };
    let workspace = match workspace_raw {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    if workspace.is_empty() || !workspace.chars().all(|c| c.is_ascii_digit()) {
        return Err(Error::invalid("Invalid Toggl workspace_id"));
    }
    let start = Date::parse(start_raw).map_err(|_| {
        Error::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "import_failed",
            "Import failed. Please check your credentials and try again.",
        )
    })?;
    let end = Date::parse(end_raw).map_err(|_| {
        Error::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "import_failed",
            "Import failed. Please check your credentials and try again.",
        )
    })?;
    let source = format!("Toggl Workspace {workspace}");
    let import_id = {
        let user = user.clone();
        let source = source.clone();
        c.write(move |tx| imports::toggl_start(tx, &user, &source))
            .await?
    };
    let auth = toggl_auth(token);
    let entries_url = format!("{TOGGL_BASE}/me/time_entries?start_date={start}&end_date={end}");
    let entries_reply = c
        .app
        .send(
            http::Request::get(entries_url)
                .header("Authorization", auth.clone())
                .header("Content-Type", "application/json"),
        )
        .await;
    let entries: Vec<Value> = match entries_reply {
        Ok(reply) if reply.ok() => match reply.json::<Value>() {
            Ok(Value::Array(list)) => list,
            _ => Vec::new(),
        },
        _ => {
            let message = "Failed to fetch data from Toggl";
            let _ = c
                .write(move |tx| imports::toggl_fail(tx, import_id, message))
                .await;
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "import_failed",
                "Import failed. Please check your credentials and try again.",
            ));
        }
    };
    let projects_url = format!("{TOGGL_BASE}/workspaces/{workspace}/projects");
    let projects: Value = match c
        .app
        .send(
            http::Request::get(projects_url)
                .header("Authorization", auth)
                .header("Content-Type", "application/json"),
        )
        .await
    {
        Ok(reply) if reply.ok() => reply.json::<Value>().unwrap_or_else(|_| json!([])),
        Ok(_) | Err(_) => {
            tracing::warn!("toggl projects could not be read; importing without project names");
            json!([])
        }
    };
    let projects_map = imports::toggl_projects_map(&projects);
    c.write(move |tx| imports::toggl_apply(tx, &user, import_id, &entries, &projects_map))
        .await
        .map(Json)
}

/// Keeps the unused import warning away when another handler path drops the summary type.
#[allow(dead_code)]
fn _summary_type(_: ImportSummary) {}
