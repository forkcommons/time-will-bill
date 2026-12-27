//! Disk-backed jobs for the move-in page (`app/services/harvest_move/jobs.py`).

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Error, Instant, Result};
use twb_expenses::harvest::{self as eh, CopiedReceipt};

use crate::fetch::{atomic_write_json, fetch_all, real_now_unix};
use crate::files::{FilesResult, fetch_files};
use crate::report::{Report, ReportView, report_view};

pub const ROOT_NAME: &str = "harvest_move_in";
const STATUS_FILENAME: &str = "status.json";
const LOCK_FILENAME: &str = ".lock";
const EXPORT_PREFIX: &str = "export-";

static ACTIVE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static WRITE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn active_set() -> &'static Mutex<HashSet<String>> {
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn write_lock() -> &'static Mutex<()> {
    WRITE_LOCK.get_or_init(|| Mutex::new(()))
}

struct ActiveGuard(String);
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        active_set()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

fn mark_active(job_id: &str) -> ActiveGuard {
    active_set()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(job_id.to_owned());
    ActiveGuard(job_id.to_owned())
}

fn is_active_id(job_id: Option<&str>) -> bool {
    let Some(id) = job_id else {
        return false;
    };
    active_set()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(id)
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MissingFileCount {
    pub count: i64,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MissingFiles {
    pub export_id: String,
    pub invoice_pdfs: MissingFileCount,
    pub receipts: MissingFileCount,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct StatusReply {
    pub status: String,
    pub state: String,
    pub step: Option<String>,
    pub message: String,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub pid: Option<i64>,
    pub heartbeat: Option<String>,
    pub alive: bool,
    pub stopped: bool,
    pub can_retry: bool,
    pub export_id: Option<String>,
    pub export_folder: Option<String>,
    pub check_ok: bool,
    pub saved: bool,
    pub result_available: bool,
    pub load_ok: bool,
    pub load_unknown: bool,
    pub done: bool,
    pub copy_ready: bool,
    pub can_check: bool,
    pub can_load: bool,
    pub can_retry_files: bool,
    pub has_bill_pdfs: bool,
    pub missing_files: Option<MissingFiles>,
    pub check_report: Option<ReportView>,
    pub done_report: Option<ReportView>,
}

impl StatusReply {
    pub fn hide_prices(&mut self) {
        if let Some(report) = &mut self.check_report {
            report.hide_prices();
        }
        if let Some(report) = &mut self.done_report {
            report.hide_prices();
        }
    }
}

/// Sets the named keys to null everywhere in a JSON value (money keys that are too common to register).
pub fn null_keys(value: &mut Value, keys: &[&str]) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if keys.contains(&key.as_str()) {
                    *item = Value::Null;
                } else {
                    null_keys(item, keys);
                }
            }
        }
        Value::Array(list) => {
            for item in list {
                null_keys(item, keys);
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Fetch,
    Check,
    Load,
    Files,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Fetch => "fetch",
            Step::Check => "check",
            Step::Load => "load",
            Step::Files => "files",
        }
    }
}

pub fn root(app: &App) -> PathBuf {
    app.data_dir().join(ROOT_NAME)
}

pub fn ensure_root(root: &Path) -> PathBuf {
    let _ = std::fs::create_dir_all(root);
    root.to_path_buf()
}

fn status_path(root: &Path) -> PathBuf {
    root.join(STATUS_FILENAME)
}

fn lock_path(root: &Path) -> PathBuf {
    root.join(LOCK_FILENAME)
}

fn read_json(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn read_status(root: &Path) -> Option<Value> {
    read_json(&status_path(root)).filter(|v| v.is_object())
}

pub fn write_status(root: &Path, payload: &Value) {
    let _guard = write_lock().lock().unwrap_or_else(|e| e.into_inner());
    let _ = atomic_write_json(&status_path(root), payload);
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 121
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn safe_export_name(name: &str) -> bool {
    safe_name(name) && name.starts_with(EXPORT_PREFIX) && name.len() > EXPORT_PREFIX.len()
}

pub fn get_export_id(folder: Option<&Path>) -> Option<String> {
    let folder = folder?;
    let name = folder.file_name()?.to_string_lossy().into_owned();
    if safe_name(&name) {
        return Some(name);
    }
    let resolved = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(resolved.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    Some(format!("export-{}", hex_prefix(&digest, 8)))
}

fn hex_prefix(bytes: &[u8], count: usize) -> String {
    bytes
        .iter()
        .take(count)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn folder_hash(folder: Option<&Path>) -> Option<String> {
    let folder = folder?;
    let resolved = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(resolved.to_string_lossy().as_bytes());
    Some(
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

fn check_result_path(root: &Path, export_id: &str) -> PathBuf {
    root.join(format!("check-{export_id}.json"))
}

fn load_result_path(root: &Path, export_id: &str) -> PathBuf {
    root.join(format!("load-{export_id}.json"))
}

fn missing_files_path(root: &Path, export_id: &str) -> PathBuf {
    root.join(format!("missing-files-{export_id}.json"))
}

pub fn read_check_result(root: &Path, export_id: Option<&str>) -> Option<Value> {
    let export_id = export_id.filter(|id| safe_name(id))?;
    read_json(&check_result_path(root, export_id)).filter(|v| v.is_object())
}

pub fn read_load_result(root: &Path, export_id: Option<&str>) -> Option<Value> {
    let export_id = export_id.filter(|id| safe_name(id))?;
    read_json(&load_result_path(root, export_id)).filter(|v| v.is_object())
}

pub fn read_missing_files(root: &Path, export_id: Option<&str>) -> Option<MissingFiles> {
    let export_id = export_id.filter(|id| safe_name(id))?;
    let payload = read_json(&missing_files_path(root, export_id))?;
    if payload.get("export_id").and_then(Value::as_str) != Some(export_id) {
        return None;
    }
    serde_json::from_value(payload).ok()
}

fn has_successful_load(root: &Path, export_id: &str) -> bool {
    let Some(payload) = read_load_result(root, Some(export_id)) else {
        return false;
    };
    payload.get("saved").and_then(Value::as_bool) == Some(true)
        || payload
            .get("report")
            .and_then(|r| r.get("saved"))
            .and_then(Value::as_bool)
            == Some(true)
}

fn has_load_started(root: &Path, export_id: Option<&str>) -> bool {
    let Some(export_id) = export_id else {
        return false;
    };
    let Some(payload) = read_load_result(root, Some(export_id)) else {
        return false;
    };
    payload.get("load_started").and_then(Value::as_bool) == Some(true)
        || has_successful_load(root, export_id)
}

fn is_export_dir(path: &Path) -> bool {
    path.is_dir()
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(safe_export_name)
}

fn sorted_export_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_export_dir(p))
        .collect();
    folders.sort_by(|a, b| {
        let ma = std::fs::metadata(a).and_then(|m| m.modified()).ok();
        let mb = std::fs::metadata(b).and_then(|m| m.modified()).ok();
        let na = a
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let nb = b
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        mb.cmp(&ma).then(nb.cmp(&na))
    });
    folders
}

fn latest_export_folder(root: &Path) -> Option<PathBuf> {
    sorted_export_dirs(root).into_iter().next()
}

pub fn loaded_export_folder(root: &Path) -> Option<PathBuf> {
    for folder in sorted_export_dirs(root) {
        let Some(name) = folder.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if has_successful_load(root, name) {
            return Some(folder);
        }
    }
    None
}

pub fn find_export_folder(root: &Path, status: Option<&Value>) -> Option<PathBuf> {
    if let Some(status) = status {
        if let Some(folder_name) = status.get("export_folder").and_then(Value::as_str)
            && safe_name(folder_name)
        {
            let candidate = root.join(folder_name);
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
        if let Some(export_id) = status.get("export_id").and_then(Value::as_str)
            && safe_export_name(export_id)
        {
            let candidate = root.join(export_id);
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    latest_export_folder(root)
}

fn remove_marker_files(root: &Path, export_id: &str) {
    for path in [
        check_result_path(root, export_id),
        load_result_path(root, export_id),
        missing_files_path(root, export_id),
        root.join(format!("bill-pdfs-{export_id}.zip")),
    ] {
        let _ = std::fs::remove_file(path);
    }
}

fn is_under(root: &Path, target: &Path) -> bool {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let target = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    target != root && target.starts_with(&root)
}

fn delete_unloaded_export(root: &Path, folder: Option<&Path>) -> bool {
    let Some(folder) = folder else {
        return false;
    };
    if !is_under(root, folder) {
        return false;
    }
    let Some(name) = folder.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if has_load_started(root, Some(name)) {
        return false;
    }
    if std::fs::remove_dir_all(folder).is_err() {
        return false;
    }
    remove_marker_files(root, name);
    true
}

fn cleanup_unloaded_exports(root: &Path, keep: Option<&Path>) {
    let _ = ensure_root(root);
    let keep_canon = keep.and_then(|k| std::fs::canonicalize(k).ok());
    for folder in sorted_export_dirs(root) {
        if keep_canon.is_some()
            && std::fs::canonicalize(&folder).ok().as_ref() == keep_canon.as_ref()
        {
            continue;
        }
        let Some(name) = folder
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        if has_load_started(root, Some(&name)) {
            continue;
        }
        if std::fs::remove_dir_all(&folder).is_ok() {
            remove_marker_files(root, &name);
        }
    }
}

fn acquire_lock(root: &Path, job_id: &str) -> bool {
    let _ = ensure_root(root);
    let path = lock_path(root);
    let _guard = write_lock().lock().unwrap_or_else(|e| e.into_inner());
    if path.exists() {
        // Only this program may use the folder. A lock that is not one of the running jobs is stale.
        let existing = read_json(&path);
        let existing_id = existing
            .as_ref()
            .and_then(|v| v.get("job_id"))
            .and_then(Value::as_str);
        if is_active_id(existing_id) {
            return false;
        }
        let _ = std::fs::remove_file(&path);
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            let _ = write!(
                file,
                "{}",
                json!({"job_id": job_id, "acquired": Instant::now().to_string()})
            );
            true
        }
        Err(_) => false,
    }
}

fn release_lock(root: &Path, job_id: Option<&str>) {
    let path = lock_path(root);
    if let Some(job_id) = job_id {
        let payload = read_json(&path);
        if payload
            .as_ref()
            .and_then(|v| v.get("job_id"))
            .and_then(Value::as_str)
            .is_some_and(|id| id != job_id)
        {
            return;
        }
    }
    let _ = std::fs::remove_file(path);
}

pub fn is_job_active(root: &Path) -> bool {
    if let Some(status) = read_status(root)
        && status.get("status").and_then(Value::as_str) == Some("running")
        && is_active_id(status.get("job_id").and_then(Value::as_str))
    {
        return true;
    }
    if let Some(lock) = read_json(&lock_path(root)) {
        return is_active_id(lock.get("job_id").and_then(Value::as_str));
    }
    false
}

fn status_string(raw: &Value, key: &str) -> Option<String> {
    raw.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn public_status(root: &Path) -> Value {
    let Some(raw) = read_status(root) else {
        return json!({
            "status": "idle",
            "state": "idle",
            "step": null,
            "message": "",
            "started": null,
            "finished": null,
            "pid": null,
            "heartbeat": null,
            "export_id": null,
            "export_folder": null,
            "check_ok": false,
            "saved": false,
            "result_available": false,
            "alive": false,
            "stopped": false,
            "can_retry": false,
        });
    };
    let status = status_string(&raw, "status").unwrap_or_else(|| "failed".to_owned());
    let mut payload = json!({
        "status": status,
        "state": status_string(&raw, "state").unwrap_or_else(|| status.clone()),
        "step": raw.get("step").cloned().unwrap_or(Value::Null),
        "message": status_string(&raw, "message").unwrap_or_default(),
        "started": raw.get("started").cloned().unwrap_or(Value::Null),
        "finished": raw.get("finished").cloned().unwrap_or(Value::Null),
        "pid": raw.get("pid").cloned().unwrap_or(Value::Null),
        "heartbeat": raw.get("heartbeat").cloned().unwrap_or(Value::Null),
        "export_id": raw.get("export_id").cloned().unwrap_or(Value::Null),
        "export_folder": raw.get("export_folder").cloned().unwrap_or(Value::Null),
        "check_ok": raw.get("check_ok").and_then(Value::as_bool).unwrap_or(false),
        "saved": raw.get("saved").and_then(Value::as_bool).unwrap_or(false),
        "result_available": raw.get("result_available").and_then(Value::as_bool).unwrap_or(false),
        "alive": false,
        "stopped": false,
        "can_retry": false,
    });
    if payload["status"] == "running" && !is_active_id(raw.get("job_id").and_then(Value::as_str)) {
        payload["status"] = Value::String("stopped".to_owned());
        payload["state"] = Value::String("stopped".to_owned());
        payload["stopped"] = Value::Bool(true);
        payload["can_retry"] = Value::Bool(true);
        if payload["finished"].is_null() {
            payload["finished"] = Value::String(Instant::from_unix(real_now_unix()).to_string());
        }
        payload["message"] = Value::String("The job stopped before it finished.".to_owned());
    } else if payload["status"] == "running" {
        payload["alive"] = Value::Bool(true);
    } else if payload["status"] == "failed" {
        payload["can_retry"] = Value::Bool(true);
    }
    payload
}

fn has_ok_check(root: &Path, folder: Option<&Path>) -> bool {
    let Some(folder) = folder else {
        return false;
    };
    let Some(export_id) = get_export_id(Some(folder)) else {
        return false;
    };
    let Some(payload) = read_check_result(root, Some(&export_id)) else {
        return false;
    };
    if payload.get("export_id").and_then(Value::as_str) != Some(export_id.as_str())
        || payload.get("ok").and_then(Value::as_bool) != Some(true)
    {
        return false;
    }
    if let Some(expected) = payload.get("folder_hash").and_then(Value::as_str)
        && folder_hash(Some(folder)).as_deref() != Some(expected)
    {
        return false;
    }
    payload
        .get("report")
        .and_then(|r| r.get("ok"))
        .and_then(Value::as_bool)
        == Some(true)
}

fn can_check(folder: Option<&Path>) -> bool {
    folder.is_some_and(|folder| {
        folder.join("manifest.json").is_file()
            && read_json(&folder.join("manifest.json"))
                .and_then(|m| m.get("complete").and_then(Value::as_bool))
                == Some(true)
    })
}

fn has_bill_pdfs(folder: Option<&Path>) -> bool {
    let Some(folder) = folder else {
        return false;
    };
    let Ok(entries) = std::fs::read_dir(folder.join("files").join("invoices")) else {
        return false;
    };
    entries.flatten().any(|e| {
        let path = e.path();
        path.is_file()
            && path
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case("pdf"))
    })
}

fn report_from_result(payload: &Value) -> Option<ReportView> {
    let report_value = payload.get("report")?.clone();
    serde_json::from_value::<Report>(report_value)
        .ok()
        .map(|report| report_view(&report))
}

/// The safe public reply of the status door.
pub fn status_reply(app: &App) -> Result<StatusReply> {
    let root = root(app);
    let raw = read_status(&root);
    let mut public = public_status(&root);
    let mut folder = find_export_folder(&root, raw.as_ref());
    let mut export_id = folder.as_deref().and_then(|f| get_export_id(Some(f)));
    if export_id.is_none() {
        export_id = public
            .get("export_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
    let mut load_result = read_load_result(&root, export_id.as_deref());
    let mut load_ok = load_result.as_ref().is_some_and(|l| {
        l.get("saved").and_then(Value::as_bool) == Some(true)
            && l.get("export_id").and_then(Value::as_str) == export_id.as_deref()
    });
    let active = public.get("status").and_then(Value::as_str) == Some("running");
    if !load_ok
        && !active
        && let Some(loaded) = loaded_export_folder(&root)
    {
        folder = Some(loaded);
        export_id = folder.as_deref().and_then(|f| get_export_id(Some(f)));
        load_result = read_load_result(&root, export_id.as_deref());
        load_ok = load_result.as_ref().is_some_and(|l| {
            l.get("saved").and_then(Value::as_bool) == Some(true)
                && l.get("export_id").and_then(Value::as_str) == export_id.as_deref()
        });
    }
    let check_ok = has_ok_check(&root, folder.as_deref());
    let copy_ready = can_check(folder.as_deref());
    let load_unknown = !active && !load_ok && has_load_started(&root, export_id.as_deref());
    if load_unknown
        && matches!(
            public.get("status").and_then(Value::as_str),
            Some("stopped") | Some("failed")
        )
    {
        public["message"] =
            Value::String("We do not know if the data was saved. Click Check to see.".to_owned());
    }
    let missing_files = read_missing_files(&root, export_id.as_deref());
    let can_check_now = !active && folder.is_some() && copy_ready && !load_ok;
    let can_load_now = !active && folder.is_some() && check_ok && !load_ok;
    let can_retry_files = !active && missing_files.is_some() && folder.is_some() && copy_ready;
    let export_folder_name = folder
        .as_ref()
        .and_then(|f| f.file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let status = public
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("idle")
        .to_owned();
    public["export_id"] = json!(export_id.clone().or_else(|| {
        public
            .get("export_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }));
    public["export_folder"] = json!(export_folder_name.clone().or_else(|| {
        public
            .get("export_folder")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }));
    public["check_ok"] = json!(check_ok);
    public["load_ok"] = json!(load_ok);
    public["load_unknown"] = json!(load_unknown);
    public["done"] = json!(load_ok);
    public["copy_ready"] = json!(copy_ready);
    public["can_check"] = json!(can_check_now);
    public["can_load"] = json!(can_load_now);
    public["can_retry_files"] = json!(can_retry_files);
    public["missing_files"] = json!(missing_files);
    public["has_bill_pdfs"] = json!(has_bill_pdfs(folder.as_deref()));

    let check_result = read_check_result(&root, export_id.as_deref());
    let check_report = if !load_ok {
        check_result.as_ref().and_then(report_from_result)
    } else {
        None
    };
    let done_report = if load_ok {
        load_result
            .as_ref()
            .filter(|l| l.get("report").is_some_and(|r| r.is_object()))
            .and_then(report_from_result)
            .or_else(|| check_result.as_ref().and_then(report_from_result))
    } else {
        None
    };
    let reply = StatusReply {
        status: status.clone(),
        state: public
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or(&status)
            .to_owned(),
        step: public
            .get("step")
            .and_then(Value::as_str)
            .map(str::to_owned),
        message: public
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        started: public
            .get("started")
            .and_then(Value::as_str)
            .map(str::to_owned),
        finished: public
            .get("finished")
            .and_then(Value::as_str)
            .map(str::to_owned),
        pid: public.get("pid").and_then(Value::as_i64),
        heartbeat: public
            .get("heartbeat")
            .and_then(Value::as_str)
            .map(str::to_owned),
        alive: public
            .get("alive")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        stopped: public
            .get("stopped")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        can_retry: public
            .get("can_retry")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        export_id: public
            .get("export_id")
            .and_then(Value::as_str)
            .map(str::to_owned),
        export_folder: public
            .get("export_folder")
            .and_then(Value::as_str)
            .map(str::to_owned),
        check_ok,
        saved: public
            .get("saved")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        result_available: public
            .get("result_available")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        load_ok,
        load_unknown,
        done: load_ok,
        copy_ready,
        can_check: can_check_now,
        can_load: can_load_now,
        can_retry_files,
        has_bill_pdfs: has_bill_pdfs(folder.as_deref()),
        missing_files,
        check_report,
        done_report,
    };
    Ok(reply)
}

fn job_reply_from_status(app: &App, started: bool, see_prices: bool) -> Value {
    let fallback = || StatusReply {
        status: "failed".to_owned(),
        state: "failed".to_owned(),
        step: None,
        message: "Could not finish. Try again.".to_owned(),
        started: None,
        finished: None,
        pid: None,
        heartbeat: None,
        alive: false,
        stopped: false,
        can_retry: false,
        export_id: None,
        export_folder: None,
        check_ok: false,
        saved: false,
        result_available: false,
        load_ok: false,
        load_unknown: false,
        done: false,
        copy_ready: false,
        can_check: false,
        can_load: false,
        can_retry_files: false,
        has_bill_pdfs: false,
        missing_files: None,
        check_report: None,
        done_report: None,
    };
    let mut status_value = status_reply(app).unwrap_or_else(|_| fallback());
    if !see_prices {
        status_value.hide_prices();
    }
    let mut reply = serde_json::to_value(status_value).unwrap_or_else(|_| json!({}));
    if !see_prices {
        null_keys(&mut reply, &["total"]);
    }
    let status = reply
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("failed")
        .to_owned();
    let ok = !matches!(status.as_str(), "failed" | "stopped");
    reply["ok"] = Value::Bool(ok);
    reply["started"] = Value::Bool(started);
    if matches!(status.as_str(), "failed" | "stopped")
        && !reply
            .get("error")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    {
        let message = reply
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Could not finish. Try again.");
        reply["error"] = Value::String(message.to_owned());
    }
    reply
}

pub fn friendly_error(message: &str, step: Option<Step>, secrets: &[String]) -> String {
    let low = message.to_lowercase();
    if low.contains("run check first") {
        return "Run Check first. Nothing was saved.".to_owned();
    }
    if low.contains("enter the account id and token") {
        return "Enter the Account ID and token.".to_owned();
    }
    if low.contains("no admin user") || low.contains("not an admin") {
        return "No admin user was found.".to_owned();
    }
    if low.contains("another move is already running") {
        return "A move is already running.".to_owned();
    }
    if low.contains("no space left") || low.contains("disk full") {
        return "The disk is full. Free some space and try again.".to_owned();
    }
    if low.contains("permission denied") || low.contains("access is denied") {
        return "The server could not save the file. Check folder permissions.".to_owned();
    }
    if low.contains("could not write") || low.contains("could not create") {
        return "The server could not save the file. Check free space and folder permissions."
            .to_owned();
    }
    if matches!(step, Some(Step::Fetch) | Some(Step::Files)) {
        if low.contains("did not accept the account number or token") {
            return "Harvest did not accept the Account ID or token.".to_owned();
        }
        if low.contains("administrator token is needed")
            || low.contains("http 403")
            || low.contains("http 404")
            || low.contains("forbidden")
            || low.contains("not allowed")
            || low.contains("does not have permission")
        {
            return "Harvest did not allow this copy. Use an administrator token.".to_owned();
        }
        if low.contains("rate limit")
            || low.contains("http 429")
            || low.contains("http 5")
            || low.contains("harvest is busy")
            || low.contains("busy")
        {
            return "Harvest is busy. Wait a few minutes and try again.".to_owned();
        }
        if low.contains("request failed")
            || low.contains("connection")
            || low.contains("timeout")
            || low.contains("timed out")
            || low.contains("name or service")
            || low.contains("network")
            || low.contains("outside_unreachable")
        {
            return "Could not reach Harvest. Check your internet connection.".to_owned();
        }
    }
    if matches!(step, Some(Step::Check) | Some(Step::Load))
        && (low.contains("manifest")
            || low.contains("resource file")
            || low.contains("harvest export")
            || low.contains("invalid json")
            || low.contains("incomplete")
            || low.contains("was not found"))
    {
        return "The copied data is not complete. Start over and copy it again.".to_owned();
    }
    if step == Some(Step::Check) {
        return "The check could not finish. Nothing was saved.".to_owned();
    }
    if step == Some(Step::Load) {
        return "The load could not finish. Nothing was saved.".to_owned();
    }
    scrub_text("Could not finish. Try again.", secrets)
}

fn scrub_text(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_owned();
    let mut list: Vec<&String> = secrets.iter().filter(|s| !s.is_empty()).collect();
    list.sort_by_key(|s| std::cmp::Reverse(s.len()));
    for secret in list {
        out = out.replace(secret.as_str(), "[hidden]");
    }
    out
}

fn clean_value(value: &Value, secrets: &[String]) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                if key == "account_id" {
                    continue;
                }
                out.insert(key.clone(), clean_value(item, secrets));
            }
            Value::Object(out)
        }
        Value::Array(list) => {
            Value::Array(list.iter().map(|item| clean_value(item, secrets)).collect())
        }
        Value::String(text) => Value::String(scrub_text(text, secrets)),
        other => other.clone(),
    }
}

fn write_check_result(
    root: &Path,
    export_id: &str,
    report: &Report,
    folder: &Path,
    secrets: &[String],
) -> std::io::Result<()> {
    let payload = json!({
        "export_id": export_id,
        "folder_hash": folder_hash(Some(folder)),
        "ok": report.ok,
        "saved": false,
        "dry_run": true,
        "report": clean_value(&serde_json::to_value(report).unwrap_or(Value::Null), secrets),
    });
    atomic_write_json(&check_result_path(root, export_id), &payload)
}

fn write_load_result(
    root: &Path,
    export_id: &str,
    report: &Report,
    folder: &Path,
    secrets: &[String],
) -> std::io::Result<()> {
    let payload = json!({
        "export_id": export_id,
        "folder_hash": folder_hash(Some(folder)),
        "ok": report.ok,
        "saved": report.saved,
        "dry_run": false,
        "report": clean_value(&serde_json::to_value(report).unwrap_or(Value::Null), secrets),
    });
    atomic_write_json(&load_result_path(root, export_id), &payload)
}

fn write_load_started(root: &Path, export_id: &str, folder: &Path) {
    let payload = json!({
        "export_id": export_id,
        "folder_hash": folder_hash(Some(folder)),
        "ok": false,
        "saved": false,
        "dry_run": false,
        "load_started": true,
        "started": Instant::from_unix(real_now_unix()).to_string(),
        "report": {},
    });
    let _ = atomic_write_json(&load_result_path(root, export_id), &payload);
}

fn record_missing_files(
    root: &Path,
    export_id: &str,
    folder: &Path,
    counts: Option<&FilesResult>,
) -> Option<MissingFiles> {
    let index = read_json(&folder.join("files.json")).unwrap_or_else(|| json!({}));
    let mut invoice_labels: Map<String, Value> = Map::new();
    if let Some(rows) = read_json(&folder.join("invoices.json")).and_then(|v| v.as_array().cloned())
    {
        for row in rows {
            if let Some(id) = row.get("id") {
                let id_text = id.to_string().trim_matches('"').to_owned();
                let label = row
                    .get("number")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| id_text.clone());
                invoice_labels.insert(id_text, Value::String(label));
            }
        }
    }
    let missing_names = |key: &str, receipts: bool| -> Vec<String> {
        let Some(map) = index.get(key).and_then(Value::as_object) else {
            return Vec::new();
        };
        let mut ids: Vec<&String> = map.keys().collect();
        ids.sort();
        let mut names = Vec::new();
        for id in ids {
            let Some(entry) = map.get(id).and_then(Value::as_object) else {
                continue;
            };
            let has_path = entry
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|p| !p.is_empty());
            let has_error = entry.get("error").is_some_and(|e| !e.is_null());
            if has_path && !has_error {
                continue;
            }
            // No path and no error: an expense without a receipt is not a missing file.
            if !has_path && !has_error {
                continue;
            }
            let original = if receipts {
                entry
                    .get("original_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            } else {
                None
            };
            if let Some(name) = original {
                names.push(name);
            } else if !receipts && let Some(label) = invoice_labels.get(id).and_then(Value::as_str)
            {
                names.push(label.to_owned());
            } else {
                names.push(id.clone());
            }
        }
        names
    };
    let invoice_names = missing_names("invoice_pdfs", false);
    let receipt_names = missing_names("receipts", true);
    let mut invoice_count = invoice_names.len() as i64;
    let mut receipt_count = receipt_names.len() as i64;
    if let Some(counts) = counts {
        invoice_count = invoice_count.max(counts.invoice_pdfs.failed);
        receipt_count = receipt_count.max(counts.receipts.failed);
    }
    if invoice_count == 0 && receipt_count == 0 {
        let _ = std::fs::remove_file(missing_files_path(root, export_id));
        return None;
    }
    let payload = MissingFiles {
        export_id: export_id.to_owned(),
        invoice_pdfs: MissingFileCount {
            count: invoice_count,
            names: invoice_names,
        },
        receipts: MissingFileCount {
            count: receipt_count,
            names: receipt_names,
        },
        updated: Instant::from_unix(real_now_unix()).to_string(),
    };
    let _ = atomic_write_json(
        &missing_files_path(root, export_id),
        &serde_json::to_value(&payload).unwrap_or(Value::Null),
    );
    Some(payload)
}

// ---------------------------------------------------------------------------
// Starting jobs
// ---------------------------------------------------------------------------

fn busy_reply(app: &App) -> Value {
    let root = root(app);
    let mut reply = public_status(&root);
    if reply.get("status").and_then(Value::as_str) != Some("running") {
        reply["status"] = Value::String("running".to_owned());
        reply["state"] = Value::String("running".to_owned());
        reply["message"] = Value::String("A move is already running.".to_owned());
        reply["alive"] = Value::Bool(true);
        reply["stopped"] = Value::Bool(false);
    }
    reply["started"] = Value::Bool(false);
    reply["ok"] = Value::Bool(true);
    reply
}

fn new_export_folder(root: &Path) -> Option<(String, PathBuf)> {
    let _ = ensure_root(root);
    if loaded_export_folder(root).is_some() {
        return None;
    }
    cleanup_unloaded_exports(root, None);
    let token = twb_core::auth::random_token()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(6)
        .collect::<String>();
    let export_id = format!("export-{}-{token}", real_now_unix());
    let folder = root.join(&export_id);
    std::fs::create_dir_all(&folder).ok()?;
    Some((export_id, folder))
}

fn initial_status(
    step: Step,
    export_id: Option<&str>,
    folder: Option<&Path>,
    job_id: &str,
) -> Value {
    let now = Instant::from_unix(real_now_unix()).to_string();
    json!({
        "status": "running",
        "state": "running",
        "step": step.name(),
        "message": "Starting...",
        "started": now,
        "finished": null,
        "pid": null,
        "heartbeat": now,
        "export_id": export_id,
        "export_folder": folder.and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()),
        "job_id": job_id,
        "check_ok": false,
        "saved": false,
        "result_available": false,
    })
}

struct JobInput {
    admin_user_id: i64,
    account_id: Option<String>,
    token: Option<String>,
    folder: PathBuf,
    export_id: String,
    job_id: String,
    guard: ActiveGuard,
}

type JobOutcome = std::result::Result<(bool, String, bool, bool, bool), (String, bool)>;

fn spawn_job(app: &App, step: Step, job: JobInput) {
    let JobInput {
        admin_user_id,
        account_id,
        token,
        folder,
        export_id,
        job_id,
        guard,
    } = job;
    let app = app.clone();
    let secrets: Vec<String> = [account_id.clone(), token.clone()]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    twb_core::tokio::spawn(async move {
        let _guard = guard;
        let job_root = root(&app);
        let mut status = read_status(&job_root)
            .unwrap_or_else(|| initial_status(step, Some(&export_id), Some(&folder), &job_id));
        let update_message = |message: &str, extra: Value| {
            let mut current = read_status(&job_root).unwrap_or_else(|| status.clone());
            if current.get("job_id").and_then(Value::as_str) != Some(job_id.as_str()) {
                return;
            }
            current["message"] = Value::String(message.to_owned());
            current["heartbeat"] = Value::String(Instant::from_unix(real_now_unix()).to_string());
            if let Value::Object(extra) = extra {
                for (k, v) in extra {
                    current[k] = v;
                }
            }
            write_status(&job_root, &current);
        };
        let outcome: JobOutcome = async {
            match step {
                Step::Fetch => {
                    let account_id = account_id.unwrap_or_default();
                    let token = token.unwrap_or_default();
                    if account_id.trim().is_empty() || token.trim().is_empty() {
                        return Err(("Enter the Account ID and token.".to_owned(), false));
                    }
                    update_message("Copying your Harvest data...", json!({}));
                    let manifest = fetch_all(&app, &account_id, &token, &folder)
                        .await
                        .map_err(|e| (e.to_string(), false))?;
                    update_message("Downloading bill PDFs and receipts...", json!({}));
                    let files = fetch_files(&app, &folder)
                        .await
                        .map_err(|e| (e.to_string(), false))?;
                    let _ = record_missing_files(&job_root, &export_id, &folder, Some(&files));
                    let message = if files.failed_total() > 0 {
                        "Copied the data. Some files could not be downloaded.".to_owned()
                    } else {
                        "Copy finished. Run Check next.".to_owned()
                    };
                    let ok = manifest.get("complete").and_then(Value::as_bool) == Some(true);
                    let message = if ok {
                        message
                    } else {
                        "The copy is not complete. Try again.".to_owned()
                    };
                    Ok((ok, message, false, false, false))
                }
                Step::Files => {
                    update_message("Trying the missing files again...", json!({}));
                    let files = fetch_files(&app, &folder)
                        .await
                        .map_err(|e| (e.to_string(), false))?;
                    let missing =
                        record_missing_files(&job_root, &export_id, &folder, Some(&files));
                    let message = if missing.is_some() {
                        "Tried again. Some files are still missing.".to_owned()
                    } else {
                        "All files are here.".to_owned()
                    };
                    Ok((true, message, false, false, false))
                }
                Step::Check => {
                    update_message("Checking the copied data...", json!({}));
                    let folder_for_load = folder.clone();
                    let (report, _tasks) = app
                        .write_as(twb_core::Actor::user(admin_user_id), move |tx| {
                            crate::load::execute(tx, &folder_for_load, admin_user_id, true, &[])
                        })
                        .await
                        .map_err(|e| (e.message, false))?;
                    write_check_result(&job_root, &export_id, &report, &folder, &secrets)
                        .map_err(|_| {
                            (
                                "Could not save the result of the check. Check that the data folder can be written to and try again."
                                    .to_owned(),
                                false,
                            )
                        })?;
                    let ok = report.ok;
                    let message = if ok {
                        "Check passed. Nothing is saved yet.".to_owned()
                    } else {
                        "Check found problems. Nothing is saved yet.".to_owned()
                    };
                    Ok((ok, message, true, false, ok))
                }
                Step::Load => {
                    update_message("Bringing your data in...", json!({}));
                    if !has_ok_check(&job_root, Some(&folder)) {
                        return Err(("Run Check first. Nothing was saved.".to_owned(), false));
                    }
                    if has_successful_load(&job_root, &export_id) {
                        return Ok((
                            true,
                            "Moved in. Check the result below.".to_owned(),
                            true,
                            true,
                            true,
                        ));
                    }
                    write_load_started(&job_root, &export_id, &folder);
                    // Check first without saving, to get the receipt copy tasks.
                    let folder_for_dry = folder.clone();
                    let (dry_report, tasks) = app
                        .write_as(twb_core::Actor::user(admin_user_id), move |tx| {
                            crate::load::execute(tx, &folder_for_dry, admin_user_id, true, &[])
                        })
                        .await
                        .map_err(|e| (e.message, false))?;
                    if !dry_report.ok {
                        let _ = write_load_result(
                            &job_root,
                            &export_id,
                            &dry_report,
                            &folder,
                            &secrets,
                        );
                        return Ok((
                            false,
                            "The load could not finish. Nothing was saved.".to_owned(),
                            true,
                            false,
                            true,
                        ));
                    }
                    let copied: Vec<CopiedReceipt> = eh::copy_receipts(app.files(), &tasks)
                        .await
                        .map_err(|e| (e.message, false))?;
                    let stored_paths: Vec<String> =
                        copied.iter().map(|c| c.stored_path.clone()).collect();
                    let copied_for_load = copied.clone();
                    let folder_for_load = folder.clone();
                    let saved = app
                        .write_as(twb_core::Actor::user(admin_user_id), move |tx| {
                            crate::load::execute(
                                tx,
                                &folder_for_load,
                                admin_user_id,
                                false,
                                &copied_for_load,
                            )
                        })
                        .await;
                    match saved {
                        Ok((report, _)) => {
                            if !report.ok || !report.saved {
                                eh::remove_receipts(app.files(), &stored_paths).await;
                            }
                            let wrote = write_load_result(
                                &job_root, &export_id, &report, &folder, &secrets,
                            )
                            .is_ok();
                            if report.ok && report.saved {
                                if wrote {
                                    Ok((
                                        true,
                                        "Moved in. Check the result below.".to_owned(),
                                        true,
                                        true,
                                        true,
                                    ))
                                } else {
                                    Ok((
                                        true,
                                        "Moved in. The result could not be saved.".to_owned(),
                                        true,
                                        true,
                                        true,
                                    ))
                                }
                            } else {
                                let _ = wrote;
                                Ok((
                                    false,
                                    "The load could not finish. Nothing was saved.".to_owned(),
                                    true,
                                    false,
                                    true,
                                ))
                            }
                        }
                        Err(e) => {
                            eh::remove_receipts(app.files(), &stored_paths).await;
                            Err((e.message, false))
                        }
                    }
                }
            }
        }
        .await;
        status["finished"] = Value::String(Instant::from_unix(real_now_unix()).to_string());
        status["heartbeat"] = Value::String(Instant::from_unix(real_now_unix()).to_string());
        status["pid"] = Value::Number(std::process::id().into());
        status["job_id"] = Value::String(job_id.clone());
        match outcome {
            Ok((ok, message, result_available, saved, check_ok)) => {
                status["status"] = Value::String(if ok { "ok" } else { "failed" }.to_owned());
                status["state"] = Value::String(if ok { "ok" } else { "failed" }.to_owned());
                status["message"] = Value::String(message);
                status["check_ok"] = Value::Bool(check_ok);
                status["saved"] = Value::Bool(saved);
                status["result_available"] = Value::Bool(result_available);
            }
            Err((message, committed)) => {
                let readable = if committed {
                    "Moved in. The result could not be saved.".to_owned()
                } else {
                    friendly_error(&message, Some(step), &secrets)
                };
                let existing_check = has_ok_check(&job_root, Some(&folder));
                status["status"] =
                    Value::String(if committed { "ok" } else { "failed" }.to_owned());
                status["state"] = Value::String(if committed { "ok" } else { "failed" }.to_owned());
                status["message"] = Value::String(readable.clone());
                status["saved"] = Value::Bool(committed);
                status["result_available"] = Value::Bool(committed);
                if step == Step::Load && existing_check {
                    status["check_ok"] = Value::Bool(true);
                }
                if step == Step::Check
                    && let Some(marker) = read_check_result(&job_root, Some(&export_id))
                {
                    status["result_available"] = Value::Bool(true);
                    status["check_ok"] =
                        Value::Bool(marker.get("ok").and_then(Value::as_bool) == Some(true));
                }
                let _ = readable;
            }
        }
        write_status(&job_root, &status);
        release_lock(&job_root, Some(&job_id));
    });
}

pub fn start_fetch(
    app: &App,
    admin_user_id: i64,
    account_id: &str,
    token: &str,
    see_prices: bool,
) -> Result<Value> {
    if account_id.trim().is_empty() || token.trim().is_empty() {
        return Err(Error::invalid("Enter the Account ID and token."));
    }
    let root = ensure_root(&root(app));
    if loaded_export_folder(&root).is_some() && !is_job_active(&root) {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "already_loaded",
            "Your Harvest data is already in. The old bill PDFs are kept here.",
        ));
    }
    let job_id = twb_core::auth::random_token();
    if !acquire_lock(&root, &job_id) {
        return Ok(busy_reply(app));
    }
    let Some((export_id, folder)) = new_export_folder(&root) else {
        release_lock(&root, Some(&job_id));
        return Err(Error::new(
            StatusCode::CONFLICT,
            "already_loaded",
            "Your Harvest data is already in. The old bill PDFs are kept here.",
        ));
    };
    write_status(
        &root,
        &initial_status(Step::Fetch, Some(&export_id), Some(&folder), &job_id),
    );
    let guard = mark_active(&job_id);
    spawn_job(
        app,
        Step::Fetch,
        JobInput {
            admin_user_id,
            account_id: Some(account_id.trim().to_owned()),
            token: Some(token.trim().to_owned()),
            folder,
            export_id,
            job_id,
            guard,
        },
    );
    Ok(job_reply_from_status(app, true, see_prices))
}

pub fn start_check(app: &App, admin_user_id: i64, see_prices: bool) -> Result<Value> {
    let root = ensure_root(&root(app));
    if is_job_active(&root) {
        return Ok(busy_reply(app));
    }
    if loaded_export_folder(&root).is_some() {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "already_loaded",
            "Your Harvest data is already in. The old bill PDFs are kept here.",
        ));
    }
    let status = read_status(&root);
    let Some(folder) = find_export_folder(&root, status.as_ref()) else {
        return Err(Error::invalid("Copy your Harvest data first."));
    };
    if !can_check(Some(&folder)) {
        return Err(Error::invalid(
            "The copied data is not complete. Start over and copy it again.",
        ));
    }
    let job_id = twb_core::auth::random_token();
    if !acquire_lock(&root, &job_id) {
        return Ok(busy_reply(app));
    }
    let export_id = get_export_id(Some(&folder)).unwrap_or_default();
    write_status(
        &root,
        &initial_status(Step::Check, Some(&export_id), Some(&folder), &job_id),
    );
    let guard = mark_active(&job_id);
    spawn_job(
        app,
        Step::Check,
        JobInput {
            admin_user_id,
            account_id: None,
            token: None,
            folder,
            export_id,
            job_id,
            guard,
        },
    );
    Ok(job_reply_from_status(app, true, see_prices))
}

pub fn start_load(app: &App, admin_user_id: i64, see_prices: bool) -> Result<Value> {
    let root = ensure_root(&root(app));
    if is_job_active(&root) {
        return Ok(busy_reply(app));
    }
    if loaded_export_folder(&root).is_some() {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "already_loaded",
            "Your Harvest data is already in. The old bill PDFs are kept here.",
        ));
    }
    let status = read_status(&root);
    let Some(folder) = find_export_folder(&root, status.as_ref()) else {
        return Err(Error::invalid("Run Check first. Nothing was saved."));
    };
    if !has_ok_check(&root, Some(&folder)) {
        return Err(Error::invalid("Run Check first. Nothing was saved."));
    }
    let job_id = twb_core::auth::random_token();
    if !acquire_lock(&root, &job_id) {
        return Ok(busy_reply(app));
    }
    let export_id = get_export_id(Some(&folder)).unwrap_or_default();
    write_status(
        &root,
        &initial_status(Step::Load, Some(&export_id), Some(&folder), &job_id),
    );
    let guard = mark_active(&job_id);
    spawn_job(
        app,
        Step::Load,
        JobInput {
            admin_user_id,
            account_id: None,
            token: None,
            folder,
            export_id,
            job_id,
            guard,
        },
    );
    Ok(job_reply_from_status(app, true, see_prices))
}

pub fn retry_files(app: &App, admin_user_id: i64, see_prices: bool) -> Result<Value> {
    let root = ensure_root(&root(app));
    let status = read_status(&root);
    let folder = find_export_folder(&root, status.as_ref()).or_else(|| loaded_export_folder(&root));
    let Some(folder) = folder else {
        return Err(Error::invalid("Copy your Harvest data first."));
    };
    if !can_check(Some(&folder)) {
        return Err(Error::invalid(
            "The copied data is not complete. Start over and copy it again.",
        ));
    }
    let job_id = twb_core::auth::random_token();
    if !acquire_lock(&root, &job_id) {
        return Ok(busy_reply(app));
    }
    let export_id = get_export_id(Some(&folder)).unwrap_or_default();
    write_status(
        &root,
        &initial_status(Step::Files, Some(&export_id), Some(&folder), &job_id),
    );
    let guard = mark_active(&job_id);
    spawn_job(
        app,
        Step::Files,
        JobInput {
            admin_user_id,
            account_id: None,
            token: None,
            folder,
            export_id,
            job_id,
            guard,
        },
    );
    Ok(job_reply_from_status(app, true, see_prices))
}

pub fn start_over(app: &App) -> Result<Value> {
    let root = ensure_root(&root(app));
    if is_job_active(&root) {
        let mut reply = public_status(&root);
        reply["started"] = Value::Bool(false);
        reply["ok"] = Value::Bool(reply.get("status").and_then(Value::as_str) != Some("failed"));
        return Ok(reply);
    }
    if loaded_export_folder(&root).is_some() {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "already_loaded",
            "Your Harvest data is already in. The old bill PDFs are kept here.",
        ));
    }
    let status = read_status(&root);
    let folder = find_export_folder(&root, status.as_ref());
    if let Some(folder) = folder {
        delete_unloaded_export(&root, Some(&folder));
    }
    cleanup_unloaded_exports(&root, None);
    let _ = std::fs::remove_file(status_path(&root));
    release_lock(&root, None);
    let mut reply = public_status(&root);
    reply["ok"] = Value::Bool(true);
    reply["started"] = Value::Bool(false);
    Ok(reply)
}

/// One ZIP of the invoice PDFs, kept on disk and rebuilt when a PDF is newer.
pub fn build_bill_pdf_zip(app: &App) -> Result<Option<Vec<u8>>> {
    let root = ensure_root(&root(app));
    let status = read_status(&root);
    let Some(folder) = find_export_folder(&root, status.as_ref()) else {
        return Ok(None);
    };
    let invoice_dir = folder.join("files").join("invoices");
    if !invoice_dir.is_dir() {
        return Ok(None);
    }
    let mut pdfs: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(&invoice_dir).map_err(Error::internal)? {
        let path = entry.map_err(Error::internal)?.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            pdfs.push(path);
        }
    }
    pdfs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    if pdfs.is_empty() {
        return Ok(None);
    }
    let export_id = get_export_id(Some(&folder)).unwrap_or_default();
    let destination = root.join(format!("bill-pdfs-{export_id}.zip"));
    let newest_pdf = pdfs
        .iter()
        .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .max();
    let reuse = std::fs::metadata(&destination)
        .and_then(|m| m.modified())
        .ok()
        .zip(newest_pdf)
        .is_some_and(|(built, newest)| built >= newest)
        && destination.is_file();
    if reuse {
        return std::fs::read(&destination)
            .map(Some)
            .map_err(|e| Error::internal(format!("Could not read the ZIP of bill PDFs: {}", e)));
    }
    let temp = root.join(format!(
        ".bill-pdfs-{export_id}.{}.zip.tmp",
        twb_core::auth::random_token()
    ));
    let build = || -> std::result::Result<(), Box<dyn std::error::Error>> {
        let file = std::fs::File::create(&temp)?;
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for pdf in &pdfs {
            let name = pdf
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            writer.start_file(name, options)?;
            let bytes = std::fs::read(pdf)?;
            writer.write_all(&bytes)?;
        }
        writer.finish()?;
        std::fs::rename(&temp, &destination)?;
        Ok(())
    };
    if let Err(e) = build() {
        let _ = std::fs::remove_file(&temp);
        return Err(Error::internal(format!(
            "Could not make the ZIP of bill PDFs: {}",
            e
        )));
    }
    std::fs::read(&destination)
        .map(Some)
        .map_err(|e| Error::internal(format!("Could not read the ZIP of bill PDFs: {}", e)))
}

#[allow(dead_code)]
fn _unused(_: Option<&Value>) {}

// Keep the `rusqlite::OptionalExtension` import used in this module's helpers when built alone.
#[allow(dead_code)]
fn _exists(tx: &twb_core::Tx, table: &str) -> bool {
    let _ = tx
        .query_row(&format!("SELECT EXISTS (SELECT 1 FROM {table})"), [], |r| {
            r.get::<_, i64>(0)
        })
        .optional();
    false
}
