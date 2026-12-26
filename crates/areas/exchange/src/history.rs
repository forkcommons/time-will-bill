//! The export and import records (`data_exports`, `data_imports`) and the files they point to.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    App, Change, Dec4, Error, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User, files,
    list,
};

use crate::rules;

/// One export operation as the old `DataExport.to_dict` gave it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ExportRecord {
    pub id: i64,
    pub user_id: i64,
    pub user: Option<String>,
    pub export_type: String,
    pub export_format: String,
    pub file_path: Option<String>,
    pub file_size: Option<i64>,
    pub status: String,
    pub filters: Value,
    pub record_count: i64,
    pub error_message: Option<String>,
    pub created_at: Instant,
    pub completed_at: Option<Instant>,
    pub expires_at: Option<Instant>,
    pub is_expired: bool,
    pub download_url: Option<String>,
}

/// One import operation as the old `DataImport.to_dict` gave it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ImportRecord {
    pub id: i64,
    pub user_id: i64,
    pub user: Option<String>,
    pub import_type: String,
    pub source_file: Option<String>,
    pub status: String,
    pub total_records: i64,
    pub successful_records: i64,
    pub failed_records: i64,
    pub error_log: Vec<Value>,
    pub import_summary: Value,
    pub started_at: Instant,
    pub completed_at: Option<Instant>,
    /// Set when the whole load was taken back.
    pub undone_at: Option<Instant>,
    /// True when this person may take the load back.
    pub can_undo: bool,
}

fn json_value(text: Option<String>, fallback: Value) -> Value {
    text.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(fallback)
}

const EXPORT_COLUMNS: &str = "e.id, e.user_id, (SELECT username FROM users WHERE users.id = e.user_id), e.export_type,
    e.export_format, e.file_path, e.file_size, e.status, e.filters, coalesce(e.record_count, 0), e.error_message,
    e.created_at, e.completed_at, e.expires_at";

fn read_export(row: &Row, now: Instant) -> twb_core::rusqlite::Result<ExportRecord> {
    let expires_at: Option<Instant> = row.get(13)?;
    let status: String = row.get(7)?;
    let id: i64 = row.get(0)?;
    Ok(ExportRecord {
        id,
        user_id: row.get(1)?,
        user: row.get(2)?,
        export_type: row.get(3)?,
        export_format: row.get(4)?,
        file_path: row.get(5)?,
        file_size: row.get(6)?,
        status: status.clone(),
        filters: json_value(row.get(8)?, json!({})),
        record_count: row.get(9)?,
        error_message: row.get(10)?,
        created_at: row.get(11)?,
        completed_at: row.get(12)?,
        expires_at,
        is_expired: expires_at.is_some_and(|at| now > at),
        download_url: (status == "completed" && !expires_at.is_some_and(|at| now > at))
            .then(|| format!("/api/v1/exports/{id}/download")),
    })
}

pub fn export_filename(export_type: &str, id: i64, format: &str) -> String {
    let lower = format.to_ascii_lowercase();
    let ext = match lower.as_str() {
        "excel" | "xlsx" => "xlsx",
        "zip" => "zip",
        "csv" => "csv",
        "pdf" => "pdf",
        other => other,
    };
    format!("{export_type}_export_{id}.{ext}")
}

pub fn find_export(r: &Reader, id: i64) -> Result<Option<ExportRecord>> {
    let now = r.now();
    Ok(r.query_row(
        &format!("SELECT {EXPORT_COLUMNS} FROM data_exports e WHERE e.id = ?1"),
        [id],
        |row| read_export(row, now),
    )
    .optional()?)
}

/// The export record when this person may see it; another person's is "not found".
pub fn visible_export(r: &Reader, user: &User, id: i64) -> Result<ExportRecord> {
    let record = find_export(r, id)?.ok_or_else(|| Error::not_found("Export not found"))?;
    if record.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Export not found"));
    }
    Ok(record)
}

pub fn export_page(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<ExportRecord>> {
    const SPEC: ListSpec = ListSpec {
        select: EXPORT_COLUMNS,
        from: "data_exports e",
        sort: &[
            ("created_at", "e.created_at"),
            ("export_type", "e.export_type"),
            ("status", "e.status"),
        ],
        default_sort: "-created_at",
        search: &["e.export_type", "e.export_format", "e.status"],
        ..ListSpec::DEFAULT
    };
    let mut filter = twb_core::Filter::new();
    if !user.is_admin {
        filter.bind("e.user_id = ?", user.id);
    }
    let now = r.now();
    list(r, user, &SPEC, query, filter, |row| read_export(row, now))
}

pub fn create_export(
    tx: &Tx,
    user: &User,
    export_type: &str,
    export_format: &str,
    filters: Option<Value>,
) -> Result<i64> {
    let now = tx.now();
    let filters_text = filters.map(|v| v.to_string());
    tx.execute(
        "INSERT INTO data_exports (user_id, export_type, export_format, status, filters, record_count, created_at)
         VALUES (?1, ?2, ?3, 'pending', ?4, 0, ?5)",
        params![user.id, export_type, export_format, filters_text, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(Change::created(
        "data_export",
        id,
        format!("{export_type} {export_format}"),
    ))?;
    Ok(id)
}

/// The old `DataExport.start_processing`.
pub fn start_export(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE data_exports SET status = 'processing' WHERE id = ?1",
        [id],
    )?;
    tx.log(Change::updated("data_export", id, "Export processing"))?;
    Ok(())
}

/// The old `DataExport.complete`: saves the file, its size and count, and expires after 7 days.
pub fn complete_export(
    tx: &Tx,
    id: i64,
    file_path: &str,
    file_size: i64,
    record_count: i64,
) -> Result<()> {
    let now = tx.now();
    let expires = now.add_seconds(7 * 86400);
    tx.execute(
        "UPDATE data_exports SET status = 'completed', file_path = ?1, file_size = ?2, record_count = ?3,
             completed_at = ?4, expires_at = ?5, error_message = NULL WHERE id = ?6",
        params![file_path, file_size, record_count, now, expires, id],
    )?;
    tx.log(
        Change::updated("data_export", id, "Export completed").after(
            &json!({"file_size": file_size, "record_count": record_count, "expires_at": expires}),
        ),
    )?;
    Ok(())
}

/// The old `DataExport.fail` (and `is_expired` reads `expires_at` through [`ExportRecord::is_expired`]).
pub fn fail_export(tx: &Tx, id: i64, message: &str) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE data_exports SET status = 'failed', error_message = ?1, completed_at = ?2 WHERE id = ?3",
        params![message, now, id],
    )?;
    tx.log(Change::updated("data_export", id, "Export failed").after(&json!({"error": message})))?;
    Ok(())
}

/// Stores the generated export file in the files folder. Returns the relative path.
pub async fn store_export_file(
    app: &App,
    export_type: &str,
    id: i64,
    format: &str,
    bytes: Vec<u8>,
) -> Result<(String, String, i64)> {
    let name = export_filename(export_type, id, format);
    let stored = app
        .files()
        .save(
            "exports",
            &name,
            &bytes,
            files::Rules {
                max_bytes: 256 * 1024 * 1024,
                extensions: &["csv", "xlsx", "json", "zip", "pdf"],
            },
        )
        .await?;
    Ok((stored.path, name, stored.size as i64))
}

pub async fn read_export_file(app: &App, path: &str) -> Result<Vec<u8>> {
    app.files().read(path).await
}

// ---------------------------------------------------------------------------
// Imports
// ---------------------------------------------------------------------------

const IMPORT_COLUMNS: &str =
    "i.id, i.user_id, (SELECT username FROM users WHERE users.id = i.user_id), i.import_type,
    i.source_file, i.status, coalesce(i.total_records, 0), coalesce(i.successful_records, 0),
    coalesce(i.failed_records, 0), i.error_log, i.import_summary, i.started_at, i.completed_at,
    (SELECT undone_at FROM exchange_import_runs r WHERE r.import_id = i.id),
    (SELECT count(*) FROM exchange_import_changes c WHERE c.import_id = i.id)";

fn read_import(row: &Row) -> twb_core::rusqlite::Result<ImportRecord> {
    let error_log: Vec<Value> = match json_value(row.get(9)?, json!([])) {
        Value::Array(items) => items,
        other => vec![other],
    };
    let changes: i64 = row.get(14)?;
    let undone_at: Option<Instant> = row.get(13)?;
    Ok(ImportRecord {
        id: row.get(0)?,
        user_id: row.get(1)?,
        user: row.get(2)?,
        import_type: row.get(3)?,
        source_file: row.get(4)?,
        status: row.get(5)?,
        total_records: row.get(6)?,
        successful_records: row.get(7)?,
        failed_records: row.get(8)?,
        error_log,
        import_summary: json_value(row.get(10)?, json!({})),
        started_at: row.get(11)?,
        completed_at: row.get(12)?,
        undone_at,
        can_undo: undone_at.is_none() && changes > 0,
    })
}

pub fn find_import(r: &Reader, id: i64) -> Result<Option<ImportRecord>> {
    Ok(r.query_row(
        &format!("SELECT {IMPORT_COLUMNS} FROM data_imports i WHERE i.id = ?1"),
        [id],
        read_import,
    )
    .optional()?)
}

pub fn visible_import(r: &Reader, user: &User, id: i64) -> Result<ImportRecord> {
    let record = find_import(r, id)?.ok_or_else(|| Error::not_found("Import not found"))?;
    if record.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Import not found"));
    }
    Ok(record)
}

pub fn import_page(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<ImportRecord>> {
    const SPEC: ListSpec = ListSpec {
        select: IMPORT_COLUMNS,
        from: "data_imports i",
        sort: &[
            ("started_at", "i.started_at"),
            ("import_type", "i.import_type"),
            ("status", "i.status"),
        ],
        default_sort: "-started_at",
        search: &["i.import_type", "i.source_file", "i.status"],
        ..ListSpec::DEFAULT
    };
    let mut filter = twb_core::Filter::new();
    if !user.is_admin {
        filter.bind("i.user_id = ?", user.id);
    }
    list(r, user, &SPEC, query, filter, read_import)
}

/// Makes the `data_imports` row and its run row; the old `DataImport(user_id, import_type, source_file)`.
pub fn create_import(
    tx: &Tx,
    user: &User,
    import_type: &str,
    source_file: Option<&str>,
) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO data_imports (user_id, import_type, source_file, status, total_records,
             successful_records, failed_records, started_at)
         VALUES (?1, ?2, ?3, 'pending', 0, 0, 0, ?4)",
        params![user.id, import_type, source_file, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO exchange_import_runs (import_id, user_id, import_type) VALUES (?1, ?2, ?3)",
        params![id, user.id, import_type],
    )?;
    tx.log(Change::created(
        "data_import",
        id,
        format!("{import_type} import"),
    ))?;
    Ok(id)
}

/// The old `DataImport.start_processing`.
pub fn start_import(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE data_imports SET status = 'processing' WHERE id = ?1",
        [id],
    )?;
    tx.log(Change::updated("data_import", id, "Import processing"))?;
    Ok(())
}

/// The old `DataImport.update_progress`.
pub fn progress_import(tx: &Tx, id: i64, total: i64, successful: i64, failed: i64) -> Result<()> {
    let status = if failed > 0 && successful > 0 {
        "partial"
    } else if failed > 0 {
        "failed"
    } else {
        "processing"
    };
    tx.execute(
        "UPDATE data_imports SET total_records = ?1, successful_records = ?2, failed_records = ?3, status = ?4
         WHERE id = ?5",
        params![total, successful, failed, status, id],
    )?;
    Ok(())
}

/// The old `DataImport.add_error`: adds one error (and the row, when given) to the JSON error log.
pub fn add_import_error(tx: &Tx, id: i64, message: &str, record: Option<&Value>) -> Result<()> {
    let raw: Option<String> = tx.query_row(
        "SELECT error_log FROM data_imports WHERE id = ?1",
        [id],
        |x| x.get(0),
    )?;
    let mut errors: Vec<Value> = match json_value(raw, json!([])) {
        Value::Array(items) => items,
        _ => Vec::new(),
    };
    let mut entry = serde_json::Map::new();
    entry.insert("error".to_owned(), Value::String(message.to_owned()));
    entry.insert("timestamp".to_owned(), Value::String(tx.now().to_string()));
    if let Some(record) = record {
        entry.insert("record".to_owned(), record.clone());
    }
    errors.push(Value::Object(entry));
    tx.execute(
        "UPDATE data_imports SET error_log = ?1 WHERE id = ?2",
        params![Value::Array(errors).to_string(), id],
    )?;
    Ok(())
}

/// The old `DataImport.set_summary`.
pub fn set_import_summary(tx: &Tx, id: i64, summary: &Value) -> Result<()> {
    tx.execute(
        "UPDATE data_imports SET import_summary = ?1 WHERE id = ?2",
        params![summary.to_string(), id],
    )?;
    Ok(())
}

/// The old `DataImport.complete`.
pub fn complete_import(tx: &Tx, id: i64) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE data_imports SET status = 'completed', completed_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    tx.log(Change::updated("data_import", id, "Import completed"))?;
    Ok(())
}

/// The old `DataImport.partial_complete`.
pub fn partial_complete_import(tx: &Tx, id: i64) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE data_imports SET status = 'partial', completed_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    tx.log(Change::updated(
        "data_import",
        id,
        "Import partly completed",
    ))?;
    Ok(())
}

/// The old `DataImport.fail`.
pub fn fail_import(tx: &Tx, id: i64, message: Option<&str>) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE data_imports SET status = 'failed', completed_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    if let Some(message) = message {
        add_import_error(tx, id, message, None)?;
    }
    tx.log(Change::updated("data_import", id, "Import failed"))?;
    Ok(())
}

pub fn record_created(tx: &Tx, import_id: i64, entity_type: &str, entity_id: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO exchange_import_changes (import_id, entity_type, entity_id, action, created_at)
         VALUES (?1, ?2, ?3, 'created', ?4)",
        params![import_id, entity_type, entity_id, tx.now()],
    )?;
    Ok(())
}

pub fn record_updated(
    tx: &Tx,
    import_id: i64,
    entity_type: &str,
    entity_id: i64,
    before: &Value,
) -> Result<()> {
    tx.execute(
        "INSERT INTO exchange_import_changes (import_id, entity_type, entity_id, action, before_json, created_at)
         VALUES (?1, ?2, ?3, 'updated', ?4, ?5)",
        params![import_id, entity_type, entity_id, before.to_string(), tx.now()],
    )?;
    Ok(())
}

pub fn mark_undone(tx: &Tx, import_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE exchange_import_runs SET undone_at = ?1 WHERE import_id = ?2",
        params![tx.now(), import_id],
    )?;
    tx.log(Change::updated("data_import", import_id, "Import undone"))?;
    Ok(())
}

/// An export that has been recorded as processing but could not be finished.
pub fn mark_failed_quietly(tx: &Tx, id: i64, message: &str) {
    let _ = fail_export(tx, id, message);
}

/// Hours from seconds as the export columns show them.
pub fn hours_text(seconds: i64) -> Dec4 {
    rules::hours(seconds)
}
