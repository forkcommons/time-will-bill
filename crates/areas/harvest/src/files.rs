//! Download Harvest invoice PDFs and expense receipts (`app/services/harvest_move/files.py`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value, json};
use twb_core::App;
use twb_core::http::{Redirects, Request, Url};

use crate::fetch::{FetchError, atomic_write_json, real_now_unix};

pub const MAX_ATTEMPTS: u32 = 3;
pub const RETRY_DELAYS: [f64; 2] = [1.0, 2.0];
pub const DEFAULT_RETRY_AFTER: f64 = 15.0;
pub const MAX_RETRY_AFTER: f64 = 60.0;
pub const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_REDIRECTS: u32 = 3;
pub const BATCH_SIZE: usize = 25;
pub const PREFIX_BYTES: usize = 512;
pub const ALLOWED_RECEIPT_EXTENSIONS: [&str; 6] =
    [".pdf", ".png", ".jpg", ".jpeg", ".gif", ".webp"];
pub const USER_AGENT: &str = "time-will-bill-move-in";

pub const BASE_URL_ERROR: &str = "Harvest base URL must be an HTTPS harvestapp.com address";
pub const SIGN_IN_ERROR: &str = "Harvest asked for a sign-in";
pub const TOO_LARGE_ERROR: &str = "File exceeds the 25 MB limit";
pub const WRONG_INVOICE_TYPE_ERROR: &str = "Downloaded file is not a PDF";
pub const WRONG_RECEIPT_TYPE_ERROR: &str = "Downloaded receipt is not a supported PDF or image";
pub const DOWNLOAD_FAILED_ERROR: &str = "File download failed";

type FResult<T> = std::result::Result<T, FetchError>;

#[derive(Debug, Clone, Default)]
pub struct Count {
    pub saved: i64,
    pub failed: i64,
    pub skipped: i64,
}

#[derive(Debug, Clone, Default)]
pub struct FilesResult {
    pub invoice_pdfs: Count,
    pub receipts: Count,
}

impl FilesResult {
    pub fn to_json(&self) -> Value {
        json!({
            "invoice_pdfs": {"saved": self.invoice_pdfs.saved, "failed": self.invoice_pdfs.failed, "skipped": self.invoice_pdfs.skipped},
            "receipts": {"saved": self.receipts.saved, "failed": self.receipts.failed, "skipped": self.receipts.skipped},
        })
    }
    pub fn failed_total(&self) -> i64 {
        self.invoice_pdfs.failed + self.receipts.failed
    }
}

fn read_json(path: &Path) -> FResult<Value> {
    let bytes = std::fs::read(path)
        .map_err(|e| FetchError(format!("could not read {}: {e}", path.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| FetchError(format!("invalid JSON in {}", path.display())))
}

fn require_complete_manifest(folder: &Path) -> FResult<Value> {
    let manifest = read_json(&folder.join("manifest.json"))
        .map_err(|_| FetchError("Harvest export manifest is missing or unreadable".to_owned()))?;
    match manifest.as_object() {
        Some(obj) if obj.get("complete").and_then(Value::as_bool) == Some(true) => Ok(manifest),
        _ => Err(FetchError("Harvest export is not complete".to_owned())),
    }
}

fn read_resource_rows(folder: &Path, name: &str) -> FResult<Vec<Value>> {
    let path = folder.join(format!("{name}.json"));
    match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(FetchError(format!("Could not read the {name} export"))),
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Array(rows)) => Ok(rows),
            _ => Err(FetchError(format!("Harvest export {name} is not a list"))),
        },
    }
}

fn valid_id(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Number(n) if n.is_u64() => Some(n.to_string()),
        Value::Number(n) if n.is_i64() => {
            let v = n.as_i64().unwrap();
            (v >= 0).then(|| v.to_string())
        }
        Value::String(s)
            if !s.is_empty() && s.is_ascii() && s.chars().all(|c| c.is_ascii_digit()) =>
        {
            Some(s.clone())
        }
        _ => None,
    }
}

fn current_ids(rows: &[Value]) -> HashSet<String> {
    rows.iter()
        .filter_map(|row| valid_id(row.get("id")))
        .collect()
}

fn load_previous_index(path: &Path) -> (Map<String, Value>, Map<String, Value>) {
    let Ok(bytes) = std::fs::read(path) else {
        return (Map::new(), Map::new());
    };
    let Ok(Value::Object(payload)) = serde_json::from_slice::<Value>(&bytes) else {
        return (Map::new(), Map::new());
    };
    let take = |key: &str| match payload.get(key) {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    (take("invoice_pdfs"), take("receipts"))
}

fn write_index(
    folder: &Path,
    invoice_pdfs: &Map<String, Value>,
    receipts: &Map<String, Value>,
    complete: bool,
) -> FResult<()> {
    let payload = json!({"invoice_pdfs": invoice_pdfs, "receipts": receipts, "complete": complete});
    atomic_write_json(&folder.join("files.json"), &payload)
        .map_err(|_| FetchError("Could not write the Harvest file index".to_owned()))
}

fn indexes_have_no_errors(
    invoice_pdfs: &Map<String, Value>,
    receipts: &Map<String, Value>,
) -> bool {
    for entries in [invoice_pdfs, receipts] {
        for entry in entries.values() {
            match entry.as_object() {
                Some(obj) if obj.get("error").is_none_or(Value::is_null) => {}
                _ => return false,
            }
        }
    }
    true
}

fn is_harvest_host(text: &str) -> bool {
    let Ok(url) = Url::parse(text) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "harvestapp.com" || host.ends_with(".harvestapp.com")
}

/// `"https"`, `"host"` or `"invalid"` when the URL is not an allowed public HTTPS address.
fn https_url_issue(raw: &str) -> Option<&'static str> {
    let text = raw.trim();
    if text.is_empty() {
        return Some("invalid");
    }
    let Ok(url) = Url::parse(text) else {
        return Some("invalid");
    };
    if url.scheme() != "https" {
        return Some("https");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Some("host");
    }
    let Some(host) = url.host_str() else {
        return Some("invalid");
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || !host.contains('.') {
        return Some("host");
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Some("host");
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Some("host");
    }
    None
}

fn load_company_base(folder: &Path) -> (Option<String>, Option<String>) {
    let company = match std::fs::read(folder.join("company.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    {
        Some(Value::Object(obj)) => Value::Object(obj),
        Some(_) => {
            return (
                None,
                Some("Harvest company information is unavailable".to_owned()),
            );
        }
        None => {
            return (
                None,
                Some("Harvest company information is unavailable".to_owned()),
            );
        }
    };
    let Some(base_uri) = company
        .get("base_uri")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return (None, Some(BASE_URL_ERROR.to_owned()));
    };
    if https_url_issue(base_uri).is_some() || !is_harvest_host(base_uri) {
        return (None, Some(BASE_URL_ERROR.to_owned()));
    }
    (Some(base_uri.trim_end_matches('/').to_owned()), None)
}

fn contained_path(folder: &Path, relative: &str) -> Option<PathBuf> {
    let base = std::fs::canonicalize(folder).ok()?;
    let candidate = base.join(relative);
    let parent = candidate.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    let parent_real = std::fs::canonicalize(parent).ok()?;
    parent_real.strip_prefix(&base).ok()?;
    Some(parent_real.join(candidate.file_name()?))
}

fn existing_saved_path(
    folder: &Path,
    kind: &str,
    file_id: &str,
    entry: Option<&Value>,
) -> Option<String> {
    let expected: Vec<String> = if kind == "invoice" {
        vec![format!("files/invoices/{file_id}.pdf")]
    } else {
        ALLOWED_RECEIPT_EXTENSIONS
            .iter()
            .map(|ext| format!("files/receipts/{file_id}{ext}"))
            .collect()
    };
    if let Some(saved) = entry
        .and_then(Value::as_object)
        .and_then(|o| o.get("path"))
        .and_then(Value::as_str)
        .filter(|p| expected.iter().any(|e| e == p))
        && contained_path(folder, saved).is_some_and(|p| p.is_file())
    {
        return Some(saved.to_owned());
    }
    expected
        .into_iter()
        .find(|relative| contained_path(folder, relative).is_some_and(|p| p.is_file()))
}

fn detect_extension(prefix: &[u8]) -> Option<&'static str> {
    if prefix.starts_with(b"%PDF-") {
        return Some(".pdf");
    }
    if prefix.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(".png");
    }
    if prefix.starts_with(b"\xff\xd8\xff") {
        return Some(".jpg");
    }
    if prefix.starts_with(b"GIF87a") || prefix.starts_with(b"GIF89a") {
        return Some(".gif");
    }
    if prefix.len() >= 12 && &prefix[..4] == b"RIFF" && &prefix[8..12] == b"WEBP" {
        return Some(".webp");
    }
    None
}

fn looks_like_html(prefix: &[u8]) -> bool {
    let mut sample = prefix;
    if sample.starts_with(b"\xef\xbb\xbf") {
        sample = &sample[3..];
    }
    while let Some((&first, rest)) = sample.split_first() {
        if matches!(first, b' ' | b'\t' | b'\r' | b'\n') {
            sample = rest;
        } else {
            break;
        }
    }
    let lower: Vec<u8> = sample
        .iter()
        .take(64)
        .map(|b| b.to_ascii_lowercase())
        .collect();
    let starts = |needle: &[u8]| lower.starts_with(needle);
    if starts(b"<!doctype html") || starts(b"<html") || starts(b"<head") || starts(b"<body") {
        return true;
    }
    if starts(b"<?xml") || starts(b"<!--") {
        let all = String::from_utf8_lossy(
            &sample
                .iter()
                .take(PREFIX_BYTES)
                .map(|b| b.to_ascii_lowercase())
                .collect::<Vec<_>>(),
        )
        .into_owned();
        return all.contains("<html") || all.contains("<!doctype html");
    }
    false
}

fn retry_after_seconds(headers: &[(String, String)]) -> f64 {
    let value = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
        .map(|(_, v)| v.trim().parse::<f64>());
    match value {
        Some(Ok(seconds)) if seconds.is_finite() && seconds >= 0.0 => seconds.min(MAX_RETRY_AFTER),
        _ => DEFAULT_RETRY_AFTER,
    }
}

async fn wait(seconds: f64) {
    if seconds > 0.0 {
        twb_core::tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
    }
}

struct Downloaded {
    body: Vec<u8>,
}

async fn send_with_retries(
    app: &App,
    url: &str,
    delay_scale: f64,
) -> std::result::Result<Downloaded, String> {
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        if app.stopping() {
            return Err("Interrupted while waiting to retry file download".to_owned());
        }
        let request = Request::get(url)
            .header("User-Agent", USER_AGENT)
            .redirects(Redirects::AtMost(MAX_REDIRECTS))
            .max_reply(MAX_FILE_BYTES);
        let reply = match app.send(request).await {
            Ok(reply) => reply,
            Err(e) => {
                if attempt >= MAX_ATTEMPTS {
                    let reason = if e.code == "outside_too_large" {
                        TOO_LARGE_ERROR
                    } else {
                        "File download failed after 3 attempts"
                    };
                    return Err(reason.to_owned());
                }
                wait(RETRY_DELAYS[(attempt - 1) as usize] * delay_scale).await;
                continue;
            }
        };
        let status = reply.status;
        if status == 429 {
            if attempt >= MAX_ATTEMPTS {
                return Err("Download failed after 3 attempts (HTTP 429)".to_owned());
            }
            wait(retry_after_seconds(&reply.headers) * delay_scale).await;
            continue;
        }
        if (500..=599).contains(&status) {
            if attempt >= MAX_ATTEMPTS {
                return Err(format!("Download failed after 3 attempts (HTTP {status})"));
            }
            wait(RETRY_DELAYS[(attempt - 1) as usize] * delay_scale).await;
            continue;
        }
        if (300..400).contains(&status) {
            // Core follows three redirects; a reply still here is a redirect it did not take.
            let has_location = reply.headers.iter().any(|(name, value)| {
                name.eq_ignore_ascii_case("location") && !value.trim().is_empty()
            });
            return Err(if has_location {
                "Too many redirects".to_owned()
            } else {
                "Invalid redirect URL".to_owned()
            });
        }
        if !(200..300).contains(&status) {
            if looks_like_html(&reply.body) {
                return Err(SIGN_IN_ERROR.to_owned());
            }
            return Err(format!("Download failed with HTTP {status}"));
        }
        if reply.body.len() > MAX_FILE_BYTES {
            return Err(TOO_LARGE_ERROR.to_owned());
        }
        return Ok(Downloaded { body: reply.body });
    }
}

async fn download_file(
    app: &App,
    folder: &Path,
    url: &str,
    kind: &str,
    file_id: &str,
    delay_scale: f64,
) -> (Option<String>, Option<String>) {
    let issue = https_url_issue(url);
    if let Some(issue) = issue {
        return match (kind, issue) {
            ("receipt", "https") => (None, Some("Receipt URL must use HTTPS".to_owned())),
            ("receipt", "host") => (None, Some("Receipt host is not allowed".to_owned())),
            _ => (None, Some("Invalid receipt URL".to_owned())),
        };
    }
    let downloaded = match send_with_retries(app, url, delay_scale).await {
        Ok(d) => d,
        Err(error) => return (None, Some(error)),
    };
    let body = downloaded.body;
    let prefix = &body[..body.len().min(PREFIX_BYTES)];
    if looks_like_html(prefix) {
        return (None, Some(SIGN_IN_ERROR.to_owned()));
    }
    let extension = detect_extension(prefix);
    let (dir, final_name) = if kind == "invoice" {
        if extension != Some(".pdf") {
            return (None, Some(WRONG_INVOICE_TYPE_ERROR.to_owned()));
        }
        ("files/invoices", format!("{file_id}.pdf"))
    } else {
        let Some(ext) = extension else {
            return (None, Some(WRONG_RECEIPT_TYPE_ERROR.to_owned()));
        };
        ("files/receipts", format!("{file_id}{ext}"))
    };
    let relative = format!("{dir}/{final_name}");
    let Some(destination) = contained_path(folder, &relative) else {
        return (None, Some("Could not save downloaded file".to_owned()));
    };
    let token = twb_core::auth::random_token()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(10)
        .collect::<String>();
    let temp = destination.with_file_name(format!(".{final_name}.{token}.tmp"));
    match std::fs::write(&temp, &body).and_then(|_| std::fs::rename(&temp, &destination)) {
        Ok(()) => (Some(relative), None),
        Err(_) => {
            let _ = std::fs::remove_file(&temp);
            (None, Some("Could not save downloaded file".to_owned()))
        }
    }
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Saves invoice PDFs and expense receipts beside a complete Harvest JSON export.
pub async fn fetch_files(app: &App, folder: &Path) -> FResult<FilesResult> {
    fetch_files_with_delay_scale(app, folder, 1.0).await
}

pub async fn fetch_files_with_delay_scale(
    app: &App,
    folder: &Path,
    delay_scale: f64,
) -> FResult<FilesResult> {
    let _manifest = require_complete_manifest(folder)?;
    let invoices = read_resource_rows(folder, "invoices")?;
    let expenses = read_resource_rows(folder, "expenses")?;
    let (base_uri, base_error) = load_company_base(folder);
    let (previous_invoice, previous_receipt) = load_previous_index(&folder.join("files.json"));
    let invoice_ids = current_ids(&invoices);
    let receipt_ids = current_ids(&expenses);
    let mut invoice_index: Map<String, Value> = previous_invoice
        .into_iter()
        .filter(|(k, v)| invoice_ids.contains(k) && v.is_object())
        .collect();
    let mut receipt_index: Map<String, Value> = previous_receipt
        .into_iter()
        .filter(|(k, v)| receipt_ids.contains(k) && v.is_object())
        .collect();
    let mut counts = FilesResult::default();
    let mut unindexed_failures = 0i64;
    let mut processed_since_flush = 0usize;

    macro_rules! advance_batch {
        () => {
            processed_since_flush += 1;
            if processed_since_flush >= BATCH_SIZE {
                write_index(folder, &invoice_index, &receipt_index, false)?;
                processed_since_flush = 0;
            }
        };
    }

    let mut seen_invoices: HashSet<String> = HashSet::new();
    for row in &invoices {
        if app.stopping() {
            return Err(FetchError("Interrupted while downloading files".to_owned()));
        }
        let Some(obj) = row.as_object() else {
            counts.invoice_pdfs.failed += 1;
            unindexed_failures += 1;
            advance_batch!();
            continue;
        };
        let Some(invoice_id) = valid_id(obj.get("id")) else {
            counts.invoice_pdfs.failed += 1;
            unindexed_failures += 1;
            advance_batch!();
            continue;
        };
        if !seen_invoices.insert(invoice_id.clone()) {
            continue;
        }
        if let Some(path) = existing_saved_path(
            folder,
            "invoice",
            &invoice_id,
            invoice_index.get(&invoice_id),
        ) {
            invoice_index.insert(invoice_id, json!({"path": path, "error": null}));
            counts.invoice_pdfs.skipped += 1;
            advance_batch!();
            continue;
        }
        let error: String;
        if let Some(base_error) = &base_error {
            error = base_error.clone();
        } else if let Some(base_uri) = &base_uri {
            let client_key = obj
                .get("client_key")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if client_key.is_empty() {
                error = "Invoice is missing a client key".to_owned();
            } else {
                let pdf_url = format!(
                    "{base_uri}/client/invoices/{}.pdf",
                    percent_encode(client_key)
                );
                if https_url_issue(&pdf_url).is_some() {
                    error = "Invalid invoice PDF URL".to_owned();
                } else {
                    let (relative, download_error) =
                        download_file(app, folder, &pdf_url, "invoice", &invoice_id, delay_scale)
                            .await;
                    if let Some(relative) = relative {
                        invoice_index.insert(invoice_id, json!({"path": relative, "error": null}));
                        counts.invoice_pdfs.saved += 1;
                        advance_batch!();
                        continue;
                    }
                    error = download_error.unwrap_or_else(|| DOWNLOAD_FAILED_ERROR.to_owned());
                }
            }
        } else {
            error = BASE_URL_ERROR.to_owned();
        }
        invoice_index.insert(invoice_id, json!({"path": null, "error": error}));
        counts.invoice_pdfs.failed += 1;
        advance_batch!();
    }

    let mut seen_receipts: HashSet<String> = HashSet::new();
    for row in &expenses {
        if app.stopping() {
            return Err(FetchError("Interrupted while downloading files".to_owned()));
        }
        let Some(obj) = row.as_object() else {
            counts.receipts.failed += 1;
            unindexed_failures += 1;
            advance_batch!();
            continue;
        };
        let expense_id = valid_id(obj.get("id"));
        let receipt = obj.get("receipt");
        let invalid_metadata = receipt.is_some_and(|r| !r.is_null() && !r.is_object());
        let receipt_data = receipt.and_then(Value::as_object);
        let receipt_url = receipt_data
            .and_then(|r| r.get("url"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let has_receipt = receipt_data.is_some_and(|r| {
            r.get("url").is_some_and(|u| {
                !u.is_null() && !u.as_str().is_some_and(|s| s.trim().is_empty())
            })
        });
        let original_name = receipt_data
            .and_then(|r| r.get("file_name"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let Some(expense_id) = expense_id else {
            if has_receipt || invalid_metadata {
                counts.receipts.failed += 1;
                unindexed_failures += 1;
            } else {
                counts.receipts.skipped += 1;
            }
            advance_batch!();
            continue;
        };
        if !seen_receipts.insert(expense_id.clone()) {
            continue;
        }
        if invalid_metadata {
            receipt_index.insert(
                expense_id,
                json!({"path": null, "error": "Invalid receipt metadata", "original_name": null}),
            );
            counts.receipts.failed += 1;
            advance_batch!();
            continue;
        }
        if !has_receipt {
            // An expense without a receipt is not a missing file; leave it out of the index.
            counts.receipts.skipped += 1;
            advance_batch!();
            continue;
        }
        if let Some(path) = existing_saved_path(
            folder,
            "receipt",
            &expense_id,
            receipt_index.get(&expense_id),
        ) {
            receipt_index.insert(
                expense_id,
                json!({"path": path, "error": null, "original_name": original_name}),
            );
            counts.receipts.skipped += 1;
            advance_batch!();
            continue;
        }
        let mut error: Option<String> = None;
        match receipt_url {
            None => error = Some("Invalid receipt URL".to_owned()),
            Some(url) => match https_url_issue(url) {
                Some("https") => error = Some("Receipt URL must use HTTPS".to_owned()),
                Some("host") => error = Some("Receipt host is not allowed".to_owned()),
                Some(_) => error = Some("Invalid receipt URL".to_owned()),
                None => {}
            },
        }
        if error.is_none()
            && let Some(url) = receipt_url
        {
            let (relative, download_error) =
                download_file(app, folder, url, "receipt", &expense_id, delay_scale).await;
            if let Some(relative) = relative {
                receipt_index.insert(
                    expense_id,
                    json!({"path": relative, "error": null, "original_name": original_name}),
                );
                counts.receipts.saved += 1;
                advance_batch!();
                continue;
            }
            error = Some(download_error.unwrap_or_else(|| DOWNLOAD_FAILED_ERROR.to_owned()));
        }
        receipt_index.insert(
            expense_id,
            json!({"path": null, "error": error, "original_name": original_name}),
        );
        counts.receipts.failed += 1;
        advance_batch!();
    }

    let all_errors_cleared =
        unindexed_failures == 0 && indexes_have_no_errors(&invoice_index, &receipt_index);
    write_index(folder, &invoice_index, &receipt_index, all_errors_cleared)?;
    let _ = real_now_unix();
    Ok(counts)
}
