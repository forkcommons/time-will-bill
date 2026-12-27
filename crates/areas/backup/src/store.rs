//! Full backups (ZIP archive) and data backups (JSON), restore, pruning and the daily job.
//! The backup archive holds manifest.json, db.sqlite, settings.json and files/ (uploads), as the old
//! program's app/utils/backup.py.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::backup::Backup;
use twb_core::rusqlite::types::ValueRef;
use twb_core::rusqlite::{Connection, OptionalExtension, params};
use twb_core::{App, Dec4, Error, Instant, Reader, Result, Tx, User};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::rules::format_hhmm;

const ARCHIVE_PREFIX: &str = "timewillbill_backup_";

/// One backup file on disk.
#[derive(Debug, Clone, Serialize, TS)]
pub struct BackupFile {
    /// The file name (old `BackupService.list_backups`).
    pub name: String,
    /// The same file name (old admin backups page).
    pub filename: String,
    pub path: String,
    pub size: i64,
    /// Size in MB with two decimals, as text (old page showed `{{ size_mb }} MB`).
    pub size_mb: String,
    pub created: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BackupListReply {
    /// All backups that fit the search and sort, newest first (old admin page list).
    pub backups: Vec<BackupFile>,
    pub items: Vec<BackupFile>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub backups_dir: String,
    pub retention_days: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct BackupCreated {
    pub success: bool,
    pub message: String,
    pub backup_path: String,
    pub backup_size: i64,
    pub backup_name: String,
    pub filepath: String,
    pub file_size: i64,
    pub filename: String,
    pub download_url: String,
    pub backup: BackupFile,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DataBackupCreated {
    pub success: bool,
    pub message: String,
    pub export_id: Option<i64>,
    pub filename: String,
    pub filepath: String,
    pub file_size: i64,
    pub record_count: i64,
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DeleteReply {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RestoreStatistics {
    pub message: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RestoreReply {
    pub success: bool,
    pub message: String,
    pub import_id: Option<i64>,
    pub statistics: RestoreStatistics,
    /// After a restore without the old secret key: the one-time code that the administrator gives
    /// to people with the second step of sign-in. They sign in with their password and this code,
    /// then set up the second step again.
    pub restore_code: Option<String>,
    /// Stored service keys that cannot be opened with the key of this computer now. They must be
    /// entered again.
    pub enter_again: Vec<String>,
}

fn random_suffix() -> String {
    twb_core::auth::random_token()
        .replace(['-', '_'], "x")
        .chars()
        .take(16)
        .collect()
}

fn stamp(app: &App) -> String {
    app.now().chrono().format("%Y%m%d_%H%M%S").to_string()
}

/// The folder where backups are kept: the `backup_folder` setting when given, else `<data>/backups`.
pub async fn backup_dir(app: &App) -> Result<PathBuf> {
    let configured: String = app.read(|r| r.setting("backup_folder")).await?;
    let dir = resolve_dir(app, configured.trim());
    writable_dir(dir)
}

fn resolve_dir(app: &App, configured: &str) -> PathBuf {
    if configured.is_empty() {
        app.data_dir().join("backups")
    } else {
        let path = PathBuf::from(configured);
        if path.is_absolute() {
            path
        } else {
            app.data_dir().join(path)
        }
    }
}

fn writable_dir(dir: PathBuf) -> Result<PathBuf> {
    let bad = |e: std::io::Error| {
        Error::invalid(format!(
            "The backups folder is not writable. Choose another folder in Backup Settings or fix its permissions: {e}"
        ))
    };
    fs::create_dir_all(&dir).map_err(bad)?;
    let probe = dir.join(format!(".write-test-{}", random_suffix()));
    File::create(&probe).map_err(bad)?;
    let _ = fs::remove_file(&probe);
    Ok(dir)
}

fn size_mb(size: i64) -> String {
    let hundredths = ((size.max(0) as i128) * 100 + 524_288) / 1_048_576;
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

fn unix_now() -> Instant {
    Instant::from_unix(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    )
}

fn backup_file(path: &Path, name: &str) -> Option<BackupFile> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let size = meta.len() as i64;
    let created = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| Instant::from_unix(d.as_secs() as i64))
        .unwrap_or_else(unix_now);
    Some(BackupFile {
        name: name.to_owned(),
        filename: name.to_owned(),
        path: path.to_string_lossy().into_owned(),
        size,
        size_mb: size_mb(size),
        created,
    })
}

fn unique_name(dir: &Path, prefix: &str, stamp: &str, ext: &str) -> String {
    let base = format!("{prefix}{stamp}");
    let mut name = format!("{base}.{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{base}_{n}.{ext}");
        n += 1;
    }
    name
}

async fn retention_setting(app: &App) -> Result<i64> {
    let raw: i64 = app.read(|r| r.setting("backup_retention_days")).await?;
    Ok(if raw <= 0 { 30 } else { raw })
}

/// `GET /api/v1/backups`: the archive files, newest first.
pub async fn list(
    app: &App,
    page: u32,
    per_page: u32,
    q: Option<&str>,
    sort: Option<&str>,
) -> Result<BackupListReply> {
    let dir = backup_dir(app).await?;
    let retention_days = retention_setting(app).await?;
    let mut all = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let low = name.to_ascii_lowercase();
            if !low.ends_with(".zip") || low.starts_with("restore_") {
                continue;
            }
            if let Some(file) = backup_file(&entry.path(), &name) {
                all.push(file);
            }
        }
    }
    if let Some(text) = q.map(str::trim).filter(|t| !t.is_empty()) {
        let needle = text.to_lowercase();
        all.retain(|b| b.name.to_lowercase().contains(&needle));
    }
    match sort.unwrap_or("-created") {
        "name" => all.sort_by(|a, b| a.name.cmp(&b.name)),
        "-name" => all.sort_by(|a, b| b.name.cmp(&a.name)),
        "created" => all.sort_by(|a, b| a.created.cmp(&b.created).then(a.name.cmp(&b.name))),
        "size" => all.sort_by(|a, b| a.size.cmp(&b.size).then(a.name.cmp(&b.name))),
        "-size" => all.sort_by(|a, b| b.size.cmp(&a.size).then(a.name.cmp(&b.name))),
        _ => all.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name))),
    }
    let total = all.len() as i64;
    let per_page = per_page.clamp(1, 100);
    let page = page.max(1);
    let offset = usize::try_from((page - 1) as u64 * u64::from(per_page)).unwrap_or(usize::MAX);
    let items: Vec<BackupFile> = all
        .iter()
        .skip(offset)
        .take(per_page as usize)
        .cloned()
        .collect();
    Ok(BackupListReply {
        backups: all,
        items,
        total,
        page,
        per_page,
        backups_dir: dir.to_string_lossy().into_owned(),
        retention_days,
    })
}

fn snapshot_db(r: &Reader, dest: &Path) -> Result<()> {
    let mut dst = Connection::open(dest)?;
    {
        let backup = Backup::new(r, &mut dst)?;
        backup.run_to_completion(1000, Duration::from_millis(0), None)?;
    }
    Ok(())
}

fn settings_json(r: &Reader) -> Result<String> {
    let mut map = serde_json::Map::new();
    {
        let mut q = r.prepare("SELECT * FROM settings ORDER BY id LIMIT 1")?;
        let names: Vec<String> = q.column_names().iter().map(|s| (*s).to_owned()).collect();
        let mut rows = q.query([])?;
        if let Some(row) = rows.next()? {
            for (i, name) in names.iter().enumerate() {
                map.insert(name.clone(), sql_value(row.get_ref(i)?));
            }
        }
    }
    let mut q = r.prepare("SELECT key, value FROM core_settings ORDER BY key")?;
    let rows = q.query_map([], |x| Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, value) = row?;
        map.entry(key).or_insert(Value::String(value));
    }
    Ok(serde_json::to_string_pretty(&Value::Object(map))?)
}

fn sql_value(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ValueRef::Text(b) => Value::String(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Blob(b) => {
            let mut hex = String::from("hex:");
            for byte in b {
                hex.push_str(&format!("{byte:02x}"));
            }
            Value::String(hex)
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn add_directory(
    zf: &mut ZipWriter<File>,
    current: &Path,
    arc_prefix: &str,
    skip: &Path,
    opts: SimpleFileOptions,
    visited: &mut HashSet<PathBuf>,
) -> Result<()> {
    if !current.is_dir() {
        return Ok(());
    }
    let real = fs::canonicalize(current).unwrap_or_else(|_| current.to_path_buf());
    if !visited.insert(real) {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(current)?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if same_path(&path, skip) {
            continue;
        }
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().replace('\\', "/");
        let arc = format!("{arc_prefix}/{name}");
        if meta.is_dir() {
            add_directory(zf, &path, &arc, skip, opts, visited)?;
        } else if meta.is_file() {
            let mut file = File::open(&path)?;
            zf.start_file(&arc, opts).map_err(Error::internal)?;
            std::io::copy(&mut file, zf)?;
        }
    }
    Ok(())
}

fn write_archive(
    dir: &Path,
    app: &App,
    archive_path: &Path,
    snap_path: &Path,
    manifest: &Value,
    settings: &str,
) -> Result<()> {
    let file = File::create(archive_path)?;
    let mut zf = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zf.start_file("manifest.json", opts)
        .map_err(Error::internal)?;
    zf.write_all(serde_json::to_string_pretty(manifest)?.as_bytes())?;
    zf.start_file("db.sqlite", opts).map_err(Error::internal)?;
    let mut db = File::open(snap_path)?;
    std::io::copy(&mut db, &mut zf)?;
    zf.start_file("settings.json", opts)
        .map_err(Error::internal)?;
    zf.write_all(settings.as_bytes())?;
    let files = app.data_dir().join("files");
    let mut visited = HashSet::new();
    add_directory(&mut zf, &files, "files", dir, opts, &mut visited)?;
    zf.finish().map_err(Error::internal)?;
    Ok(())
}

/// Creates the full archive `<timewillbill_backup_YYYYMMDD_HHMMSS.zip>` in the backup folder.
pub async fn create_archive(app: &App) -> Result<BackupCreated> {
    let _ = sweep_restore_leftovers(app, None, None).await;
    let dir = backup_dir(app).await?;
    let snap_path = dir.join(format!(".snapshot-{}.sqlite", random_suffix()));
    let snap_for_read = snap_path.clone();
    let snapshot = app.read(move |r| snapshot_db(r, &snap_for_read)).await;
    if let Err(e) = snapshot {
        let _ = fs::remove_file(&snap_path);
        return Err(e);
    }
    let loaded = app
        .read(|r| {
            let tz = r.office_zone()?;
            let now = r.now();
            let stamp = now.local(tz).format("%Y%m%d_%H%M%S").to_string();
            let created_at = now.local(tz).format("%Y-%m-%dT%H:%M:%S").to_string();
            let settings = settings_json(r)?;
            Ok((stamp, created_at, settings))
        })
        .await;
    let (stamp, created_at, settings) = match loaded {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&snap_path);
            return Err(e);
        }
    };
    let name = unique_name(&dir, ARCHIVE_PREFIX, &stamp, "zip");
    let archive_path = dir.join(&name);
    let manifest = json!({
        "created_at": created_at,
        "db_type": "sqlite",
        "alembic_revision": Value::Null,
        "app_version": env!("CARGO_PKG_VERSION"),
        // A hash of secret.key, never the key. The archive does not hold the key.
        "secret_key_fingerprint": app.secret_key_fingerprint(),
    });
    let written = write_archive(&dir, app, &archive_path, &snap_path, &manifest, &settings);
    let _ = fs::remove_file(&snap_path);
    if let Err(e) = written {
        let _ = fs::remove_file(&archive_path);
        return Err(e);
    }
    let backup =
        backup_file(&archive_path, &name).ok_or_else(|| Error::internal("archive missing"))?;
    Ok(BackupCreated {
        success: true,
        message: "Backup created successfully".to_owned(),
        backup_path: archive_path.to_string_lossy().into_owned(),
        backup_size: backup.size,
        backup_name: name.clone(),
        filepath: archive_path.to_string_lossy().into_owned(),
        file_size: backup.size,
        filename: name.clone(),
        download_url: format!("/api/v1/backups/{name}/download"),
        backup,
    })
}

/// Tables of the JSON data backup, with their Dec4 columns (from the schema comments).
const DATA_TABLES: &[(&str, &str, &[&str])] = &[
    (
        "users",
        "users",
        &[
            "standard_hours_per_day",
            "standard_hours_per_week",
            "daily_hour_limit_override",
            "weekly_hour_limit_override",
            "compliance_standard_daily_hours",
            "compliance_standard_weekly_hours",
        ],
    ),
    (
        "clients",
        "clients",
        &["default_hourly_rate", "prepaid_hours_monthly"],
    ),
    (
        "projects",
        "projects",
        &["hourly_rate", "estimated_hours", "budget_amount"],
    ),
    ("tasks", "tasks", &["estimated_hours", "hourly_rate"]),
    (
        "time_entries",
        "time_entries",
        &["billable_rate", "cost_rate"],
    ),
    ("user_cost_rates", "user_cost_rates", &["cost_rate"]),
    ("expenses", "expenses", &["amount", "tax_amount"]),
    (
        "expense_categories",
        "expense_categories",
        &["monthly_budget", "quarterly_budget", "yearly_budget"],
    ),
    (
        "mileage",
        "mileage",
        &[
            "start_odometer",
            "end_odometer",
            "distance_km",
            "distance_miles",
            "rate_per_km",
            "rate_per_mile",
            "calculated_amount",
        ],
    ),
    (
        "per_diems",
        "per_diems",
        &[
            "full_day_rate",
            "half_day_rate",
            "breakfast_deduction",
            "lunch_deduction",
            "dinner_deduction",
            "calculated_amount",
        ],
    ),
    (
        "invoices",
        "invoices",
        &[
            "subtotal",
            "tax_amount",
            "tax2_amount",
            "total_amount",
            "amount_paid",
            "discount_percent",
            "discount_amount",
            "late_fee_amount",
        ],
    ),
    ("comments", "comments", &[]),
    ("focus_sessions", "focus_sessions", &[]),
    ("recurring_blocks", "recurring_blocks", &[]),
    ("saved_filters", "saved_filters", &[]),
    ("project_costs", "project_costs", &["amount"]),
    ("weekly_goals", "weekly_time_goals", &["target_hours"]),
    ("calendar_events", "calendar_events", &[]),
];

fn secret_column(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    ["password", "secret", "token", "hash", "api_key"]
        .iter()
        .any(|word| low.contains(word))
}

fn dump_table(r: &Reader, table: &str, decimals: &[&str]) -> Result<Vec<Value>> {
    let mut q = r.prepare(&format!("SELECT * FROM {table} ORDER BY id"))?;
    let names: Vec<String> = q.column_names().iter().map(|s| (*s).to_owned()).collect();
    let rows = q.query_map([], |row| {
        let mut item = serde_json::Map::new();
        for (i, name) in names.iter().enumerate() {
            if secret_column(name) {
                continue;
            }
            let value = match row.get_ref(i)? {
                ValueRef::Integer(v) if decimals.contains(&name.as_str()) => {
                    serde_json::to_value(Dec4::from_raw(v)).unwrap_or(Value::Null)
                }
                other => sql_value(other),
            };
            item.insert(name.clone(), value);
        }
        Ok(Value::Object(item))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

/// Creates the JSON data backup (`backup_YYYYMMDD_HHMMSS.json`), as old data_export.create_backup.
pub async fn create_data_backup(app: &App, user: &User) -> Result<DataBackupCreated> {
    let dir = backup_dir(app).await?;
    let username = user.username.clone();
    let (stamp, data) = app
        .read(move |r| {
            let tz = r.office_zone()?;
            let now = r.now();
            let stamp = now.local(tz).format("%Y%m%d_%H%M%S").to_string();
            let created_at = now.local(tz).format("%Y-%m-%dT%H:%M:%S").to_string();
            let mut root = serde_json::Map::new();
            root.insert(
                "backup_info".to_owned(),
                json!({"created_by": username, "created_at": created_at, "version": "1.0"}),
            );
            for (key, table, decimals) in DATA_TABLES {
                let rows = dump_table(r, table, decimals)?;
                root.insert((*key).to_owned(), Value::Array(rows));
            }
            Ok((stamp, Value::Object(root)))
        })
        .await?;
    let name = unique_name(&dir, "backup_", &stamp, "json");
    let path = dir.join(&name);
    let text = serde_json::to_string_pretty(&data)?;
    fs::write(&path, text.as_bytes())?;
    let file_size = fs::metadata(&path)?.len() as i64;
    let record_count = data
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
    Ok(DataBackupCreated {
        success: true,
        message: "Backup created successfully".to_owned(),
        export_id: None,
        filename: name.clone(),
        filepath: path.to_string_lossy().into_owned(),
        file_size,
        record_count,
        download_url: format!("/api/v1/backups/{name}/download"),
    })
}

/// A file name of the backup folder: one part, no path, ending in `.zip` or `.json`.
pub fn safe_name(filename: &str) -> Result<String> {
    let trimmed = filename.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= 200
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains(['/', '\\', ':', '\0'])
        && !trimmed.contains("..");
    let low = trimmed.to_ascii_lowercase();
    if !valid || !(low.ends_with(".zip") || low.ends_with(".json")) {
        return Err(Error::invalid("Invalid file name."));
    }
    Ok(trimmed.to_owned())
}

fn archive_name(filename: &str) -> Result<String> {
    let name = safe_name(filename)?;
    if !name.to_ascii_lowercase().ends_with(".zip") {
        return Err(Error::invalid(
            "Invalid file type. Please choose a .zip backup archive.",
        ));
    }
    Ok(name)
}

/// Reads a backup file for download.
pub async fn read_backup(app: &App, filename: &str) -> Result<Vec<u8>> {
    let name = safe_name(filename)?;
    let dir = backup_dir(app).await?;
    let path = dir.join(&name);
    if !path.is_file() {
        return Err(Error::not_found("Backup file not found"));
    }
    Ok(fs::read(path)?)
}

pub async fn delete(app: &App, filename: &str) -> Result<DeleteReply> {
    let name = safe_name(filename)?;
    let dir = backup_dir(app).await?;
    let path = dir.join(&name);
    if !path.is_file() {
        return Err(Error::not_found("Backup file not found"));
    }
    fs::remove_file(&path)?;
    Ok(DeleteReply {
        success: true,
        message: format!("Backup \"{name}\" deleted successfully"),
    })
}

fn copy_database(from: &Path, to: &Path) -> Result<()> {
    let src = Connection::open(from)?;
    let mut dst = Connection::open(to)?;
    dst.busy_timeout(Duration::from_secs(10))?;
    {
        let backup = Backup::new(&src, &mut dst)?;
        backup.run_to_completion(1000, Duration::from_millis(0), None)?;
    }
    let _ = dst.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    Ok(())
}

fn safe_relative(rel: &str) -> bool {
    !rel.is_empty()
        && rel.split('/').all(|part| {
            !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':', '\0'])
        })
}
/// Where a restore may be stopped in a test, to prove that the old data keeps working.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStep {
    /// Before anything is read or made.
    Prepare,
    /// While the files are unpacked into the side folder.
    ExtractFiles,
    /// While the old files folder and the new one change places.
    SwapFiles,
    /// While the database file changes places.
    SwapDatabase,
    /// While the old secret key is put in place.
    SwapKey,
    /// After the swap, before the stored service keys are marked.
    MarkServices,
}

/// What the person gave about the secret key of the backup.
#[derive(Debug, Clone, Default)]
pub struct RestoreOptions {
    /// The bytes of the old `secret.key` file.
    pub secret_key: Option<Vec<u8>>,
    /// Go on without the old key: people with a second step set it up again.
    pub without_key: bool,
}

/// Removes a side folder when the restore ends, also when a step fails.
struct StagingGuard(PathBuf);

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Deletes restore files left by a crash: `restore_*.zip` in the backup folder and `.restore-*`
/// folders or files in the data folder. `keep_*` name the ones that belong to a restore in hand.
pub async fn sweep_restore_leftovers(
    app: &App,
    keep_backup: Option<&Path>,
    keep_data: Option<&Path>,
) -> Result<usize> {
    let mut removed = 0usize;
    let dir = backup_dir(app).await?;
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let low = name.to_ascii_lowercase();
            if low.starts_with("restore_") && low.ends_with(".zip") {
                let path = entry.path();
                if keep_backup.is_some_and(|keep| same_path(&path, keep)) {
                    continue;
                }
                if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    if let Ok(entries) = fs::read_dir(app.data_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".restore-") {
                let path = entry.path();
                if keep_data.is_some_and(|keep| path.starts_with(keep)) {
                    continue;
                }
                if path.is_dir() {
                    if fs::remove_dir_all(&path).is_ok() {
                        removed += 1;
                    }
                } else if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

fn read_manifest_sizes(archive_path: &Path) -> Result<(Value, u64)> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|_| Error::invalid("The backup file is not a valid ZIP archive."))?;
    let mut manifest = Value::Null;
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let (name, is_file, size) = {
            let entry = archive.by_index(i).map_err(Error::internal)?;
            (
                entry.name().trim_start_matches("./").replace('\\', "/"),
                entry.is_file(),
                entry.size(),
            )
        };
        if !is_file {
            continue;
        }
        if name == "manifest.json" {
            let mut entry = archive.by_index(i).map_err(Error::internal)?;
            let mut text = String::new();
            std::io::Read::read_to_string(&mut entry, &mut text)?;
            manifest = serde_json::from_str(&text).unwrap_or(Value::Null);
        } else if name == "db.sqlite"
            || name.starts_with("files/")
            || name.starts_with("uploads/")
            || name.starts_with("data_uploads/")
            || name.starts_with("app_uploads/")
        {
            total = total.saturating_add(size);
        }
    }
    Ok((manifest, total))
}

fn extract_database(archive_path: &Path, to: &Path) -> Result<()> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|_| Error::invalid("The backup file is not a valid ZIP archive."))?;
    let mut found = false;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(Error::internal)?;
        let name = entry.name().trim_start_matches("./").replace('\\', "/");
        if entry.is_file() && name == "db.sqlite" {
            let mut out = File::create(to)?;
            std::io::copy(&mut entry, &mut out)?;
            found = true;
            break;
        }
    }
    if !found {
        return Err(Error::invalid(
            "Backup does not contain db.sqlite for SQLite restore",
        ));
    }
    Ok(())
}

/// The database must be from this program, and is upgraded to this version before it replaces
/// anything.
fn validate_database(path: &Path) -> Result<()> {
    let mut conn = Connection::open(path)?;
    let migrations: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
        [],
        |x| x.get(0),
    )?;
    if migrations == 0 {
        return Err(Error::invalid(
            "This backup does not have a database of this program. It cannot be restored here.",
        ));
    }
    twb_schema::migrate(&mut conn, None).map_err(|e| {
        Error::invalid(format!(
            "Restore failed: the backup database cannot be upgraded to this version ({e})."
        ))
    })?;
    let bad: Option<String> = conn
        .query_row("PRAGMA integrity_check", [], |x| x.get(0))
        .optional()?;
    if bad.as_deref().is_some_and(|t| t != "ok") {
        return Err(Error::invalid(
            "The backup database is damaged and cannot be restored.",
        ));
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)?.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            copy_tree(&path, &target)?;
        } else if meta.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn prepare_files(data_dir: &Path, archive_path: &Path, staged: &Path, fail: bool) -> Result<()> {
    // Files that the archive does not have stay.
    copy_tree(&data_dir.join("files"), staged)?;
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file).map_err(Error::internal)?;
    fs::create_dir_all(staged)?;
    let real_root = fs::canonicalize(staged).unwrap_or_else(|_| staged.to_path_buf());
    for i in 0..archive.len() {
        if fail {
            return Err(Error::internal("test failure"));
        }
        let mut entry = archive.by_index(i).map_err(Error::internal)?;
        if !entry.is_file() {
            continue;
        }
        let raw = entry.name().replace('\\', "/");
        let name = raw.trim_start_matches("./");
        let mut rel: Option<String> = None;
        for prefix in ["files/", "uploads/", "data_uploads/", "app_uploads/"] {
            if let Some(rest) = name.strip_prefix(prefix) {
                rel = Some(rest.to_owned());
                break;
            }
        }
        let Some(rel) = rel else { continue };
        if !safe_relative(&rel) {
            continue;
        }
        let target = staged.join(&rel);
        let Some(parent) = target.parent() else {
            continue;
        };
        fs::create_dir_all(parent)?;
        let real_parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        if !real_parent.starts_with(&real_root) {
            continue;
        }
        let mut out = File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

fn swap_files_in(live: &Path, staged: &Path, old: &Path, fail: bool) -> Result<bool> {
    let had_old = live.exists();
    if had_old && let Err(e) = fs::rename(live, old) {
        return Err(Error::internal(e));
    }
    if fail {
        if had_old {
            let _ = fs::rename(old, live);
        }
        return Err(Error::internal("test failure"));
    }
    if let Err(e) = fs::rename(staged, live) {
        if had_old {
            let _ = fs::rename(old, live);
        }
        return Err(Error::internal(e));
    }
    Ok(had_old)
}

fn rollback_files(live: &Path, old: &Path, had_old: bool) {
    let _ = fs::remove_dir_all(live);
    if had_old {
        let _ = fs::rename(old, live);
    }
}

/// Replaces every sealed string inside a JSON value with an empty text, as a value sealed with
/// another secret key cannot be opened here. Returns true when anything changed.
fn clear_sealed_strings(value: &mut Value) -> bool {
    match value {
        Value::Object(map) => {
            let mut changed = false;
            for item in map.values_mut() {
                changed |= clear_sealed_strings(item);
            }
            changed
        }
        Value::Array(list) => {
            let mut changed = false;
            for item in list {
                changed |= clear_sealed_strings(item);
            }
            changed
        }
        Value::String(text) if text.starts_with("sealed:v1:") => {
            text.clear();
            true
        }
        _ => false,
    }
}

/// Marks the stored service keys that the new secret key cannot open: each must be entered again.
/// People with a second step keep it on, get one one-time code from the administrator, and set it
/// up again after signing in.
fn apply_without_key_repairs(tx: &Tx) -> Result<(Option<String>, Vec<String>)> {
    let mut enter_again: Vec<String> = Vec::new();
    let now = tx.now();
    let users: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT id FROM users WHERE two_factor_enabled = 1
             AND two_factor_secret IS NOT NULL AND two_factor_secret <> ''",
        )?;
        let rows = q.query_map([], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let mut restore_code: Option<String> = None;
    if !users.is_empty() {
        let raw: String = twb_core::auth::random_token()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_uppercase())
            .take(12)
            .collect();
        let code = if raw.len() == 12 {
            format!("{}-{}-{}", &raw[0..4], &raw[4..8], &raw[8..12])
        } else {
            raw.clone()
        };
        let hash = twb_core::auth::token_hash(tx, &raw);
        for uid in &users {
            tx.execute(
                "UPDATE users SET two_factor_secret = ?1, two_factor_confirmed_at = NULL WHERE id = ?2",
                params![twb_core::TWO_FACTOR_RESET_MARKER, uid],
            )?;
            tx.execute("DELETE FROM user_recovery_codes WHERE user_id = ?1", [uid])?;
            tx.execute(
                "INSERT INTO user_recovery_codes (user_id, code_hash, created_at) VALUES (?1, ?2, ?3)",
                params![uid, &hash, now],
            )?;
        }
        restore_code = Some(code);
    }
    // A secret that is off is only old remains of a setup; a new setup makes a new one.
    tx.execute(
        "UPDATE users SET two_factor_secret = NULL
         WHERE two_factor_enabled = 0 AND two_factor_secret IS NOT NULL AND two_factor_secret <> ''",
        [],
    )?;

    let column_names: HashSet<String> = {
        let mut q = tx.prepare("SELECT name FROM pragma_table_info('settings')")?;
        let rows = q.query_map([], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<HashSet<_>>>()?
    };
    let secret_settings: Vec<(&'static str, &'static str)> = tx
        .registry()
        .settings
        .values()
        .filter(|s| s.kind == twb_core::settings::Kind::Secret && !s.person)
        .map(|s| (s.key, s.label))
        .collect();
    for (key, label) in secret_settings {
        if column_names.contains(key) {
            let changed = tx.execute(
                &format!("UPDATE settings SET \"{key}\" = '' WHERE \"{key}\" LIKE 'sealed:v1:%'"),
                [],
            )?;
            if changed > 0 {
                enter_again.push(label.to_owned());
            }
        } else {
            let has: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM core_settings WHERE key = ?1 AND value LIKE 'sealed:v1:%')",
                [key],
                |x| x.get(0),
            )?;
            if has {
                enter_again.push(label.to_owned());
            }
        }
    }
    // Every value sealed with the old key goes, declared or not: the one-time recovery link
    // (`core_recovery_link`) cannot be opened with the new key and must not stay behind.
    tx.execute(
        "DELETE FROM core_settings WHERE value LIKE 'sealed:v1:%'",
        [],
    )?;
    if tx.execute(
        "UPDATE webhooks SET secret = NULL WHERE secret LIKE 'sealed:v1:%'",
        [],
    )? > 0
    {
        enter_again.push("Webhook secrets".to_owned());
    }
    // Integrations: clear the config secrets and tokens the new key cannot open, and put every
    // service screen on "enter again" without letting the sync jobs run with dead keys.
    let mut service_connections = false;
    let integration_rows: Vec<(i64, String)> = {
        let mut q = tx.prepare("SELECT id, config FROM integrations WHERE config IS NOT NULL")?;
        let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    for (id, config) in integration_rows {
        let mut value: Value =
            serde_json::from_str(&config).unwrap_or(Value::Object(serde_json::Map::new()));
        if clear_sealed_strings(&mut value) {
            tx.execute(
                "UPDATE integrations SET config = ?1, is_active = 0, last_sync_status = 'enter_again',
                     last_error = NULL, updated_at = ?2 WHERE id = ?3",
                params![value.to_string(), now, id],
            )?;
            service_connections = true;
        }
    }
    let credential_integrations: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT DISTINCT integration_id FROM integration_credentials
             WHERE access_token LIKE 'sealed:v1:%' OR refresh_token LIKE 'sealed:v1:%'",
        )?;
        let rows = q.query_map([], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    for id in credential_integrations {
        // Only the column sealed with the old key is cleared. A token that was never sealed
        // (or not with the old key) still opens and stays.
        tx.execute(
            "UPDATE integration_credentials SET
                 access_token = CASE WHEN access_token LIKE 'sealed:v1:%' THEN NULL ELSE access_token END,
                 refresh_token = CASE WHEN refresh_token LIKE 'sealed:v1:%' THEN NULL ELSE refresh_token END,
                 updated_at = ?1
             WHERE integration_id = ?2
             AND (access_token LIKE 'sealed:v1:%' OR refresh_token LIKE 'sealed:v1:%')",
            params![now, id],
        )?;
        tx.execute(
            "UPDATE integrations SET is_active = 0, last_sync_status = 'enter_again',
                 last_error = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        service_connections = true;
    }
    if service_connections {
        enter_again.push("Service connections".to_owned());
    }
    // Payment gateways store each field in the config: only a field sealed with the old key is
    // cleared, while public ids and other non-secret fields stay. A legacy config sealed as one
    // whole string cannot be read without the old key, so it becomes empty.
    let gateway_rows: Vec<(i64, String)> = {
        let mut q = tx.prepare(
            "SELECT id, config FROM payment_gateways
             WHERE config LIKE 'sealed:v1:%' OR config LIKE '%sealed:v1:%'",
        )?;
        let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?)))?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let mut gateways_changed = false;
    for (id, config) in gateway_rows {
        let next = if config.starts_with("sealed:v1:") {
            "{}".to_owned()
        } else {
            let mut value: Value =
                serde_json::from_str(&config).unwrap_or(Value::Object(serde_json::Map::new()));
            if !clear_sealed_strings(&mut value) {
                continue;
            }
            value.to_string()
        };
        tx.execute(
            "UPDATE payment_gateways SET config = ?1, is_active = 0, updated_at = ?2 WHERE id = ?3",
            params![next, now, id],
        )?;
        gateways_changed = true;
    }
    if gateways_changed {
        enter_again.push("Payment gateways".to_owned());
    }
    if tx.execute(
        "UPDATE calendar_integrations SET
             access_token = CASE WHEN access_token LIKE 'sealed:v1:%' THEN '' ELSE coalesce(access_token, '') END,
             refresh_token = CASE WHEN refresh_token LIKE 'sealed:v1:%' THEN '' ELSE coalesce(refresh_token, '') END,
             token_expires_at = CASE WHEN access_token LIKE 'sealed:v1:%' THEN NULL ELSE token_expires_at END,
             is_active = 0, last_sync_status = 'enter_again'
         WHERE access_token LIKE 'sealed:v1:%' OR refresh_token LIKE 'sealed:v1:%'",
        [],
    )? > 0
    {
        enter_again.push("Calendar connections".to_owned());
    }
    if tx.execute(
        "UPDATE invoice_links SET token_sealed = '', active = 0 WHERE token_sealed LIKE 'sealed:v1:%'",
        [],
    )? > 0
    {
        enter_again.push("Invoice links".to_owned());
    }
    if tx.execute(
        "UPDATE api_tokens SET is_active = 0 WHERE is_active = 1",
        [],
    )? > 0
    {
        enter_again.push("API keys".to_owned());
    }
    Ok((restore_code, enter_again))
}

async fn restore_run(
    app: &App,
    archive_path: &Path,
    options: &RestoreOptions,
    fail: Option<RestoreStep>,
) -> Result<RestoreReply> {
    if !archive_path.is_file() {
        return Err(Error::not_found("Backup file not found"));
    }
    if fail == Some(RestoreStep::Prepare) {
        return Err(Error::internal("test failure"));
    }
    let path_for_read = archive_path.to_path_buf();
    let (manifest, needed) =
        twb_core::tokio::task::spawn_blocking(move || read_manifest_sizes(&path_for_read))
            .await
            .map_err(Error::internal)??;
    let manifest_fp = manifest
        .get("secret_key_fingerprint")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let current_fp = app.secret_key_fingerprint();
    let mismatch = manifest_fp
        .as_deref()
        .is_some_and(|fp| fp != current_fp.as_str());
    let mut use_key: Option<Vec<u8>> = None;
    if mismatch {
        match &options.secret_key {
            Some(bytes) => {
                if bytes.len() != 32
                    || twb_core::seal::Sealer::fingerprint_of(bytes)
                        != manifest_fp.as_deref().unwrap_or("")
                {
                    return Err(Error::invalid(
                        "That file is not the secret key of this backup.",
                    ));
                }
                use_key = Some(bytes.clone());
            }
            None if options.without_key => {}
            None => {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::CONFLICT,
                    "secret_key_mismatch",
                    "This backup was made with another secret key. The second step of sign-in and the stored keys of services will not work. Give the old secret.key file, or go on without it.",
                )
                .with(
                    "will_not_work",
                    json!([
                        "The second step of sign-in: authenticator app codes",
                        "Stored keys of services: mail password, webhook secrets, calendar connections"
                    ]),
                ));
            }
        }
    }
    // The unpacked size must fit on the disk, with room for the database copy.
    let data_dir = app.data_dir().to_path_buf();
    let free = free_bytes(&data_dir)?;
    let db_size = fs::metadata(app.database_path())
        .map(|m| m.len())
        .unwrap_or(0);
    let reserve = db_size.saturating_mul(2).saturating_add(8 * 1024 * 1024);
    if free < needed.saturating_add(reserve) {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "There is not enough free space on the disk for this restore.",
        ));
    }
    let _ = sweep_restore_leftovers(app, Some(archive_path), None).await;
    let suffix = random_suffix();
    let staging = data_dir.join(format!(".restore-{suffix}"));
    fs::create_dir_all(&staging)?;
    let _staging_guard = StagingGuard(staging.clone());
    let staged_db = staging.join("db.sqlite");
    let staged_files = staging.join("files");
    let archive_for_work = archive_path.to_path_buf();
    let data_for_work = data_dir.clone();
    let staged_db_for_work = staged_db.clone();
    let staged_files_for_work = staged_files.clone();
    let fail_extract = fail == Some(RestoreStep::ExtractFiles);
    twb_core::tokio::task::spawn_blocking(move || -> Result<()> {
        extract_database(&archive_for_work, &staged_db_for_work)?;
        validate_database(&staged_db_for_work)?;
        prepare_files(
            &data_for_work,
            &archive_for_work,
            &staged_files_for_work,
            fail_extract,
        )?;
        Ok(())
    })
    .await
    .map_err(Error::internal)??;

    // Files: the old folder goes aside, the staged one takes its place.
    let live_files = data_dir.join("files");
    let old_files = data_dir.join(format!(".files-old-{suffix}"));
    let had_old = swap_files_in(
        &live_files,
        &staged_files,
        &old_files,
        fail == Some(RestoreStep::SwapFiles),
    )?;
    let old_key = if use_key.is_some() {
        fs::read(data_dir.join("secret.key")).ok()
    } else {
        None
    };
    let mut key_changed = false;
    if let Some(bytes) = &use_key {
        if fail == Some(RestoreStep::SwapKey) {
            rollback_files(&live_files, &old_files, had_old);
            return Err(Error::internal("test failure"));
        }
        if let Err(e) = app.replace_secret_key(bytes) {
            rollback_files(&live_files, &old_files, had_old);
            return Err(e);
        }
        key_changed = true;
    }

    // The safety copy of the database from before, next to it, as the old restore did.
    let live = app.database_path().to_path_buf();
    let safety = PathBuf::from(format!("{}.bak_{}", live.to_string_lossy(), stamp(app)));
    if live.is_file() {
        let (from, to) = (live.clone(), safety.clone());
        twb_core::tokio::task::spawn_blocking(move || copy_database(&from, &to))
            .await
            .map_err(Error::internal)?
            .map_err(|_| Error::internal("Failed to write SQLite database file"))?;
    }
    let swap_db = if fail == Some(RestoreStep::SwapDatabase) {
        Err(Error::internal("test failure"))
    } else {
        app.replace_database(&staged_db).await
    };
    if let Err(e) = swap_db {
        rollback_files(&live_files, &old_files, had_old);
        if key_changed && let Some(bytes) = &old_key {
            let _ = app.replace_secret_key(bytes);
        }
        return Err(e);
    }
    if fail == Some(RestoreStep::MarkServices) {
        if safety.is_file() {
            let _ = app.replace_database(&safety).await;
        }
        rollback_files(&live_files, &old_files, had_old);
        if key_changed && let Some(bytes) = &old_key {
            let _ = app.replace_secret_key(bytes);
        }
        return Err(Error::internal("test failure"));
    }
    let (restore_code, enter_again) = if mismatch && use_key.is_none() {
        app.write(apply_without_key_repairs).await?
    } else {
        (None, Vec::new())
    };
    if had_old {
        let _ = fs::remove_dir_all(&old_files);
    }
    Ok(RestoreReply {
        success: true,
        message: "Backup restored successfully".to_owned(),
        import_id: None,
        statistics: RestoreStatistics {
            message: "Backup restored successfully".to_owned(),
        },
        restore_code,
        enter_again,
    })
}

/// Restores from a backup file in the backup folder.
pub async fn restore_existing(app: &App, filename: &str) -> Result<RestoreReply> {
    restore_existing_with(app, filename, RestoreOptions::default()).await
}

/// Restores a backup of the backup folder with the secret key choice of the person.
pub async fn restore_existing_with(
    app: &App,
    filename: &str,
    options: RestoreOptions,
) -> Result<RestoreReply> {
    let name = archive_name(filename)?;
    let dir = backup_dir(app).await?;
    let path = dir.join(&name);
    if !path.is_file() {
        return Err(Error::not_found("Backup file not found."));
    }
    restore_run(app, &path, &options, None).await
}

/// Restores from an uploaded archive already written to `path`. The field name is checked here.
pub async fn restore_from_file(app: &App, filename: &str, path: &Path) -> Result<RestoreReply> {
    restore_from_file_with(app, filename, path, RestoreOptions::default(), None).await
}

/// [`restore_from_file`] with the secret key choice and an optional stop in a test.
pub async fn restore_from_file_with(
    app: &App,
    filename: &str,
    path: &Path,
    options: RestoreOptions,
    fail: Option<RestoreStep>,
) -> Result<RestoreReply> {
    if !filename.trim().is_empty() && !filename.to_ascii_lowercase().trim().ends_with(".zip") {
        return Err(Error::invalid(
            "Invalid file type. Please upload a .zip backup archive.",
        ));
    }
    restore_run(app, path, &options, fail).await
}

/// Restores from an uploaded archive in memory (small files and tests).
pub async fn restore_upload(app: &App, filename: &str, bytes: &[u8]) -> Result<RestoreReply> {
    if !filename.trim().is_empty() && !filename.to_ascii_lowercase().trim().ends_with(".zip") {
        return Err(Error::invalid(
            "Invalid file type. Please upload a .zip backup archive.",
        ));
    }
    let dir = backup_dir(app).await?;
    let temp = dir.join(format!("restore_{}.zip", random_suffix()));
    struct TempFileGuard(PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    fs::write(&temp, bytes)?;
    let _guard = TempFileGuard(temp.clone());
    restore_from_file(app, filename, &temp).await
}
/// Free bytes on the disk that holds `path`. An error stops the action; there is no fall-back.
fn space_error() -> Error {
    Error::new(
        twb_core::axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "disk_check_failed",
        "The free space on the disk cannot be read. Nothing was changed.",
    )
}

#[cfg(windows)]
pub fn free_bytes(path: &Path) -> Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "GetDiskFreeSpaceExW"]
        fn get_disk_free_space_ex_w(
            dir: *const u16,
            available: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut available: u64 = 0;
    let ok = unsafe {
        get_disk_free_space_ex_w(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(space_error())
    } else {
        Ok(available)
    }
}

#[cfg(unix)]
pub fn free_bytes(path: &Path) -> Result<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| space_error())?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc == 0 {
        Ok((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
    } else {
        Err(space_error())
    }
}

/// Deletes `timewillbill_backup_*.zip` archives older than `retention_days` (or the setting).
pub async fn prune_old_backups(app: &App, retention_days: Option<i64>) -> Result<usize> {
    let dir = backup_dir(app).await?;
    let days = match retention_days {
        Some(d) => d.max(1),
        None => retention_setting(app).await?.max(1),
    };
    let cutoff = app.now().unix() - days.saturating_mul(86_400);
    let mut removed = 0usize;
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return Ok(0),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let low = name.to_ascii_lowercase();
        if !name.starts_with(ARCHIVE_PREFIX)
            || !low.ends_with(".zip")
            || low.starts_with("restore_")
        {
            continue;
        }
        let path = entry.path();
        let meta = match fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => continue,
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(i64::MAX);
        if mtime < cutoff && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// The daily job `scheduled_backup`: make one archive at the setting `backup_time`, then prune.
pub async fn run_scheduled_backup(app: App) -> Result<()> {
    let day = app
        .read(|r| {
            let tz = r.office_zone()?;
            let now = r.now();
            let local = now.local(tz);
            let now_hm = local.format("%H:%M").to_string();
            let text: String = r.setting("backup_time")?;
            if now_hm < format_hhmm(&text) {
                return Ok(None);
            }
            let day = now.date_in(tz).to_string();
            let last: Option<String> = r
                .query_row(
                    "SELECT last_run_date FROM backup_job_state WHERE id = 1",
                    [],
                    |x| x.get(0),
                )
                .optional()?
                .flatten();
            if last.as_deref() == Some(day.as_str()) {
                return Ok(None);
            }
            Ok(Some(day))
        })
        .await?;
    let Some(day) = day else {
        return Ok(());
    };
    create_archive(&app).await?;
    let retention = retention_setting(&app).await?;
    prune_old_backups(&app, Some(retention)).await?;
    app.write(move |tx| {
        tx.execute(
            "INSERT INTO backup_job_state (id, last_run_date) VALUES (1, ?1)
             ON CONFLICT (id) DO UPDATE SET last_run_date = excluded.last_run_date",
            [&day],
        )?;
        Ok(())
    })
    .await?;
    Ok(())
}

/// Kept for the tests: the backup table names and their decimal columns.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_shown_with_two_decimals() {
        assert_eq!(size_mb(0), "0.00");
        assert_eq!(size_mb(1_048_576), "1.00");
        assert_eq!(size_mb(1_572_864), "1.50");
        assert_eq!(size_mb(10_000), "0.01");
    }

    #[test]
    fn names_stay_in_the_folder() {
        assert!(safe_name("timewillbill_backup_1.zip").is_ok());
        assert!(safe_name("backup_1.json").is_ok());
        for bad in [
            "", "../x.zip", "a/b.zip", "a\\b.zip", "C:x.zip", "x.exe", "..",
        ] {
            assert!(safe_name(bad).is_err(), "{bad}");
        }
        assert!(archive_name("backup_1.json").is_err());
    }

    #[test]
    fn the_time_text_is_hhmm() {
        assert_eq!(format_hhmm("02:00"), "02:00");
        assert_eq!(format_hhmm(" 7:5 "), "07:05");
        assert_eq!(format_hhmm("25:00"), "02:00");
        assert_eq!(format_hhmm("x"), "02:00");
    }
}
