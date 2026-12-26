//! Read-only Harvest account export (`app/services/harvest_move/fetch.py`).

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};
use twb_core::http::{Redirects, Request, Url};
use twb_core::{App, Instant};

pub const USER_AGENT: &str = "time-will-bill-move-in";
pub const PER_PAGE: u32 = 2000;
pub const MAX_ATTEMPTS: u32 = 5;
pub const RETRY_DELAYS: [f64; 4] = [1.0, 2.0, 4.0, 8.0];
pub const DEFAULT_RETRY_AFTER: f64 = 15.0;
pub const MAX_RETRY_AFTER: f64 = 60.0;
pub const AUTH_ERROR: &str = "Harvest did not accept the account number or token";
pub const DEFAULT_BASE_URL: &str = "https://api.harvestapp.com/v2";

pub const RESOURCE_NAMES: [&str; 19] = [
    "company",
    "users",
    "billable_rates",
    "cost_rates",
    "clients",
    "contacts",
    "projects",
    "user_assignments",
    "task_assignments",
    "tasks",
    "roles",
    "time_entries",
    "expense_categories",
    "expenses",
    "invoices",
    "invoice_payments",
    "estimates",
    "pto_types",
    "pto_balances",
];

fn optional(name: &str) -> bool {
    matches!(
        name,
        "roles"
            | "estimates"
            | "expenses"
            | "expense_categories"
            | "cost_rates"
            | "pto_types"
            | "pto_balances"
    )
}

#[derive(Debug, Clone)]
pub struct FetchError(pub String);

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for FetchError {}

type FResult<T> = std::result::Result<T, FetchError>;

fn err<T>(message: impl Into<String>) -> FResult<T> {
    Err(FetchError(message.into()))
}

/// The `scheme://host:port` of a URL, with the default port for a missing one.
fn origin(url: &str) -> Option<(String, String, u16)> {
    let parsed = Url::parse(url).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    Some((scheme, host, port))
}

fn join_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

fn list_url(base: &str, path: &str) -> String {
    format!("{}?per_page={PER_PAGE}", join_url(base, path))
}

fn utc_now(_app: &App) -> String {
    Instant::from_unix(real_now_unix()).to_string()
}

/// Real time, not the test clock: a job's start and finish are true stamps.
pub fn real_now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Writes JSON beside the destination and replaces it atomically.
pub fn atomic_write_json(path: &Path, payload: &Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(payload)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "out.json".to_owned());
    let token = twb_core::auth::random_token()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect::<String>();
    let temp = path.with_file_name(format!(".{name}.{token}.tmp"));
    let result = (|| -> std::io::Result<()> {
        std::fs::write(&temp, text.as_bytes())?;
        for attempt in 0..5 {
            match std::fs::rename(&temp, path) {
                Ok(()) => return Ok(()),
                Err(e) if attempt == 4 => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&temp);
    result
}

fn ensure_empty_destination(destination: &Path) -> FResult<()> {
    if !destination.exists() {
        return Ok(());
    }
    if !destination.is_dir() {
        return err("Harvest export destination must be a new or empty directory");
    }
    match std::fs::read_dir(destination) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                err("Harvest export destination must be a new or empty directory")
            } else {
                Ok(())
            }
        }
        Err(_) => err("Harvest export destination could not be read"),
    }
}

fn create_destination(destination: &Path) -> FResult<()> {
    if destination.exists() {
        if !destination.is_dir()
            || std::fs::read_dir(destination)
                .ok()
                .and_then(|mut e| e.next())
                .is_some()
        {
            return err("Harvest export destination must be a new or empty directory");
        }
        return Ok(());
    }
    std::fs::create_dir_all(destination)
        .map_err(|_| FetchError("Harvest export destination could not be created".to_owned()))
}

fn decode_json(bytes: &[u8], resource: &str) -> FResult<Value> {
    serde_json::from_slice::<Value>(bytes)
        .map_err(|_| FetchError(format!("Harvest returned invalid JSON for {resource}")))
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn retry_after_seconds(headers: &[(String, String)]) -> f64 {
    match header_value(headers, "Retry-After")
        .map(str::trim)
        .map(str::parse::<f64>)
    {
        Some(Ok(value)) if value.is_finite() && value >= 0.0 => value.min(MAX_RETRY_AFTER),
        _ => DEFAULT_RETRY_AFTER,
    }
}

async fn wait(seconds: f64) {
    if seconds > 0.0 {
        twb_core::tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
    }
}

async fn get_json(
    app: &App,
    url: &str,
    resource: &str,
    headers: &[(String, String)],
    base_origin: &(String, String, u16),
    is_optional: bool,
    delay_scale: f64,
) -> FResult<Value> {
    let Some(url_origin) = origin(url) else {
        return err(format!(
            "Refusing a request outside the Harvest API origin for {resource}"
        ));
    };
    if &url_origin != base_origin {
        return err(format!(
            "Refusing a request outside the Harvest API origin for {resource}"
        ));
    }
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        if app.stopping() {
            return err(format!("Interrupted while waiting to retry {resource}"));
        }
        let mut request = Request::get(url).redirects(Redirects::None);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        let reply = match app.send(request).await {
            Ok(reply) => reply,
            Err(e) => {
                if attempt >= MAX_ATTEMPTS {
                    return err(format!(
                        "Harvest request failed for {resource} after {MAX_ATTEMPTS} attempts ({})",
                        e.code
                    ));
                }
                wait(RETRY_DELAYS[(attempt - 1) as usize] * delay_scale).await;
                continue;
            }
        };
        let status = reply.status;
        if status == 429 {
            if attempt >= MAX_ATTEMPTS {
                return err(format!(
                    "Harvest rate limit was not cleared for {resource} after {MAX_ATTEMPTS} attempts"
                ));
            }
            wait(retry_after_seconds(&reply.headers) * delay_scale).await;
            continue;
        }
        if (500..=599).contains(&status) {
            if attempt >= MAX_ATTEMPTS {
                return err(format!(
                    "Harvest request failed for {resource} after {MAX_ATTEMPTS} attempts (HTTP {status})"
                ));
            }
            wait(RETRY_DELAYS[(attempt - 1) as usize] * delay_scale).await;
            continue;
        }
        if status == 401 {
            return err(AUTH_ERROR);
        }
        if status == 403 || status == 404 {
            if is_optional {
                return Err(FetchError(format!(
                    "__unavailable__:HTTP {status} returned for {resource}"
                )));
            }
            return err(format!(
                "Harvest returned HTTP {status} while fetching {resource}"
            ));
        }
        if (300..400).contains(&status) {
            return err(format!(
                "Harvest returned a redirect while fetching {resource}"
            ));
        }
        if !(200..300).contains(&status) {
            return err(format!(
                "Harvest returned HTTP {status} while fetching {resource}"
            ));
        }
        return decode_json(&reply.body, resource);
    }
}

fn is_administrator(user: &Value) -> bool {
    let roles_admin = user
        .get("access_roles")
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|v| v.as_str() == Some("administrator")));
    roles_admin || user.get("is_admin").and_then(Value::as_bool) == Some(true)
}

fn dedupe_by_id(rows: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut positions: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in rows {
        let key = row.get("id").and_then(|v| match v {
            Value::Number(n) => Some(n.to_string()),
            Value::String(s) => Some(s.clone()),
            _ => None,
        });
        if let Some(key) = key {
            if let Some(&pos) = positions.get(&key) {
                out[pos] = row;
                continue;
            }
            positions.insert(key, out.len());
        }
        out.push(row);
    }
    out
}

fn extract_page_rows(
    payload: &Value,
    list_key: &str,
    resource: &str,
    flexible: bool,
) -> FResult<Vec<Value>> {
    let Some(map) = payload.as_object() else {
        if flexible {
            return Err(FetchError(format!(
                "__unavailable__:Harvest returned an unexpected {resource} response"
            )));
        }
        return err(format!("Harvest returned an invalid {resource} response"));
    };
    if flexible {
        let lists: Vec<&Vec<Value>> = map.values().filter_map(|v| v.as_array()).collect();
        if lists.len() != 1 {
            return Err(FetchError(format!(
                "__unavailable__:Harvest returned no single list for {resource}"
            )));
        }
        return Ok(lists[0].clone());
    }
    match map.get(list_key).and_then(Value::as_array) {
        Some(rows) => Ok(rows.clone()),
        None => err(format!(
            "Harvest response for {resource} did not include a {list_key} list"
        )),
    }
}

fn next_link(payload: &Value, resource: &str) -> FResult<Option<String>> {
    let Some(links) = payload.get("links") else {
        return Ok(None);
    };
    let Some(links) = links.as_object() else {
        return err(format!("Harvest returned invalid links for {resource}"));
    };
    match links.get("next") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
        Some(_) => err(format!(
            "Harvest returned an invalid next-page link for {resource}"
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn fetch_pages(
    app: &App,
    first_url: &str,
    resource: &str,
    list_key: &str,
    headers: &[(String, String)],
    base_origin: &(String, String, u16),
    is_optional: bool,
    flexible: bool,
    delay_scale: f64,
) -> FResult<Vec<Value>> {
    let mut rows = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(first_url.to_owned());
    let mut current = first_url.to_owned();
    loop {
        let payload = match get_json(
            app,
            &current,
            resource,
            headers,
            base_origin,
            is_optional,
            delay_scale,
        )
        .await
        {
            Ok(v) => v,
            Err(FetchError(text)) => {
                if let Some(reason) = text.strip_prefix("__unavailable__:") {
                    return Err(FetchError(format!("__unavailable__:{reason}")));
                }
                return Err(FetchError(text));
            }
        };
        let page_rows = extract_page_rows(&payload, list_key, resource, flexible)?;
        rows.extend(page_rows);
        let Some(link) = next_link(&payload, resource)? else {
            break;
        };
        let current_url = Url::parse(&current).map_err(|_| {
            FetchError(format!(
                "Harvest returned an invalid next-page link for {resource}"
            ))
        })?;
        let next_url = current_url
            .join(&link)
            .map_err(|_| {
                FetchError(format!(
                    "Harvest returned an invalid next-page link for {resource}"
                ))
            })?
            .to_string();
        if origin(&next_url).as_ref() != Some(base_origin) {
            return err(format!(
                "Refusing a next-page link outside the Harvest API origin for {resource}"
            ));
        }
        if !visited.insert(next_url.clone()) {
            return err(format!("Repeated next-page link while fetching {resource}"));
        }
        current = next_url;
    }
    Ok(dedupe_by_id(rows))
}

#[allow(clippy::too_many_arguments)]
async fn fetch_parent_children(
    app: &App,
    parents: &[Value],
    resource: &str,
    endpoint_suffix: &str,
    list_key: &str,
    parent_key: &str,
    base_url: &str,
    base_origin: &(String, String, u16),
    headers: &[(String, String)],
    is_optional: bool,
    delay_scale: f64,
) -> FResult<Vec<Value>> {
    let mut rows = Vec::new();
    let parent_segment = if parent_key == "_user_id" {
        "users"
    } else {
        "invoices"
    };
    for parent in parents {
        let Some(parent_id) = parent.get("id") else {
            return err(format!("Harvest {resource} parent row is missing an id"));
        };
        let id_text = match parent_id {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => return err(format!("Harvest {resource} parent row is missing an id")),
        };
        let encoded: String = Url::parse(&format!("https://x.invalid/{id_text}"))
            .map(|u| u.path().trim_start_matches('/').to_owned())
            .unwrap_or(id_text.clone());
        let endpoint = format!("{parent_segment}/{encoded}/{endpoint_suffix}");
        let child_rows = fetch_pages(
            app,
            &list_url(base_url, &endpoint),
            resource,
            list_key,
            headers,
            base_origin,
            is_optional,
            false,
            delay_scale,
        )
        .await?;
        for mut row in child_rows {
            if let Some(obj) = row.as_object_mut() {
                obj.insert(parent_key.to_owned(), parent_id.clone());
                rows.push(Value::Object(obj.clone()));
            } else {
                rows.push(row);
            }
        }
    }
    Ok(dedupe_by_id(rows))
}

fn set_resource(
    manifest: &mut Value,
    name: &str,
    count: i64,
    available: bool,
    error: Option<&str>,
) {
    if let Some(resources) = manifest.get_mut("resources").and_then(Value::as_object_mut) {
        resources.insert(
            name.to_owned(),
            json!({"file": format!("{name}.json"), "count": count, "available": available, "error": error}),
        );
    }
}

fn record_failure(out_dir: &Path, manifest: &mut Value, name: &str, message: &str) {
    if manifest
        .get("resources")
        .and_then(Value::as_object)
        .is_some_and(|r| r.contains_key(name))
    {
        set_resource(manifest, name, 0, false, Some(message));
    }
    if let Some(obj) = manifest.as_object_mut() {
        obj.insert("complete".to_owned(), Value::Bool(false));
        obj.insert(
            "fetched_at".to_owned(),
            Value::String(Instant::now().to_string()),
        );
    }
    let _ = atomic_write_json(&out_dir.join("manifest.json"), manifest);
}

struct Fetcher<'a> {
    app: &'a App,
    out_dir: &'a Path,
}

impl Fetcher<'_> {
    async fn resource<F, Fut>(
        &self,
        manifest: &mut Value,
        name: &'static str,
        optional: bool,
        f: F,
    ) -> FResult<Vec<Value>>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = FResult<Vec<Value>>>,
    {
        if self.app.stopping() {
            return err(format!("Interrupted while waiting to retry {name}"));
        }
        let outcome = f().await;
        match outcome {
            Ok(rows) => {
                atomic_write_json(
                    &self.out_dir.join(format!("{name}.json")),
                    &Value::Array(rows.clone()),
                )
                .map_err(|_| FetchError(format!("Unexpected failure while saving {name}")))?;
                set_resource(manifest, name, rows.len() as i64, true, None);
                Ok(rows)
            }
            Err(FetchError(text)) => {
                if let Some(reason) = text.strip_prefix("__unavailable__:") {
                    if optional {
                        atomic_write_json(&self.out_dir.join(format!("{name}.json")), &json!([]))
                            .map_err(|_| {
                            FetchError(format!("Unexpected failure while saving {name}"))
                        })?;
                        set_resource(manifest, name, 0, false, Some(reason));
                        return Ok(Vec::new());
                    }
                    record_failure(self.out_dir, manifest, name, reason);
                    return err(reason.to_owned());
                }
                record_failure(self.out_dir, manifest, name, &text);
                err(text)
            }
        }
    }
}

/// Saves every accessible Harvest resource for an administrator token, without changing Harvest.
pub async fn fetch_all(app: &App, account_id: &str, token: &str, out_dir: &Path) -> FResult<Value> {
    fetch_all_with_delay_scale(app, account_id, token, out_dir, 1.0).await
}

pub async fn fetch_all_with_delay_scale(
    app: &App,
    account_id: &str,
    token: &str,
    out_dir: &Path,
    delay_scale: f64,
) -> FResult<Value> {
    ensure_empty_destination(out_dir)?;
    let base_url = DEFAULT_BASE_URL.trim_end_matches('/').to_owned();
    let Some(base_origin) = origin(&base_url) else {
        return err("Invalid Harvest API base URL");
    };
    let headers = vec![
        ("Authorization".to_owned(), format!("Bearer {token}")),
        ("Harvest-Account-Id".to_owned(), account_id.to_owned()),
        ("User-Agent".to_owned(), USER_AGENT.to_owned()),
    ];
    let me = get_json(
        app,
        &join_url(&base_url, "users/me"),
        "current user",
        &headers,
        &base_origin,
        false,
        delay_scale,
    )
    .await?;
    if !is_administrator(&me) {
        return err("An administrator token is needed to fetch this Harvest account");
    }
    create_destination(out_dir)?;
    let folder = out_dir.to_path_buf();
    let manifest_path = folder.join("manifest.json");
    let mut resources = Map::new();
    for name in RESOURCE_NAMES {
        resources.insert(
            name.to_owned(),
            json!({"file": format!("{name}.json"), "count": 0, "available": false, "error": null}),
        );
    }
    let mut manifest = json!({
        "format": 1,
        "account_id": account_id,
        "company": null,
        "fetched_at": utc_now(app),
        "complete": false,
        "resources": resources,
    });
    atomic_write_json(&manifest_path, &manifest)
        .map_err(|_| FetchError("Could not write the Harvest export manifest".to_owned()))?;

    // Company first: a failure here stops the copy.
    let company = match get_json(
        app,
        &join_url(&base_url, "company"),
        "company",
        &headers,
        &base_origin,
        false,
        delay_scale,
    )
    .await
    {
        Ok(value) if value.is_object() => value,
        Ok(_) => {
            record_failure(
                &folder,
                &mut manifest,
                "company",
                "Harvest returned an invalid company response",
            );
            return err("Harvest returned an invalid company response");
        }
        Err(FetchError(text)) => {
            record_failure(&folder, &mut manifest, "company", &text);
            return err(text);
        }
    };
    atomic_write_json(&folder.join("company.json"), &company)
        .map_err(|_| FetchError("Unexpected failure while saving company".to_owned()))?;
    set_resource(&mut manifest, "company", 1, true, None);
    manifest["company"] = company
        .get("name")
        .and_then(Value::as_str)
        .map(|s| Value::String(s.to_owned()))
        .unwrap_or(Value::Null);

    let f = Fetcher {
        app,
        out_dir: &folder,
    };

    let users = {
        let url = list_url(&base_url, "users");
        f.resource(&mut manifest, "users", false, || async {
            fetch_pages(
                app,
                &url,
                "users",
                "users",
                &headers,
                &base_origin,
                false,
                false,
                delay_scale,
            )
            .await
        })
        .await?
    };
    f.resource(&mut manifest, "billable_rates", false, || async {
        fetch_parent_children(
            app,
            &users,
            "billable_rates",
            "billable_rates",
            "billable_rates",
            "_user_id",
            &base_url,
            &base_origin,
            &headers,
            false,
            delay_scale,
        )
        .await
    })
    .await?;
    f.resource(&mut manifest, "cost_rates", true, || async {
        fetch_parent_children(
            app,
            &users,
            "cost_rates",
            "cost_rates",
            "cost_rates",
            "_user_id",
            &base_url,
            &base_origin,
            &headers,
            true,
            delay_scale,
        )
        .await
    })
    .await?;

    for name in [
        "clients",
        "contacts",
        "projects",
        "user_assignments",
        "task_assignments",
        "tasks",
        "roles",
        "time_entries",
        "expense_categories",
        "expenses",
    ] {
        let optional_resource = optional(name);
        let url = list_url(&base_url, name);
        f.resource(&mut manifest, name, optional_resource, || async {
            fetch_pages(
                app,
                &url,
                name,
                name,
                &headers,
                &base_origin,
                optional_resource,
                false,
                delay_scale,
            )
            .await
        })
        .await?;
    }

    let invoices = {
        let url = list_url(&base_url, "invoices");
        f.resource(&mut manifest, "invoices", false, || async {
            fetch_pages(
                app,
                &url,
                "invoices",
                "invoices",
                &headers,
                &base_origin,
                false,
                false,
                delay_scale,
            )
            .await
        })
        .await?
    };
    f.resource(&mut manifest, "invoice_payments", false, || async {
        fetch_parent_children(
            app,
            &invoices,
            "invoice_payments",
            "payments",
            "invoice_payments",
            "_invoice_id",
            &base_url,
            &base_origin,
            &headers,
            false,
            delay_scale,
        )
        .await
    })
    .await?;

    let estimates_url = list_url(&base_url, "estimates");
    f.resource(&mut manifest, "estimates", true, || async {
        fetch_pages(
            app,
            &estimates_url,
            "estimates",
            "estimates",
            &headers,
            &base_origin,
            true,
            false,
            delay_scale,
        )
        .await
    })
    .await?;

    for (name, endpoint) in [("pto_types", "pto/types"), ("pto_balances", "pto/balances")] {
        let url = list_url(&base_url, endpoint);
        f.resource(&mut manifest, name, true, || async {
            fetch_pages(
                app,
                &url,
                name,
                name,
                &headers,
                &base_origin,
                true,
                true,
                delay_scale,
            )
            .await
        })
        .await?;
    }

    manifest["complete"] = Value::Bool(true);
    manifest["fetched_at"] = Value::String(utc_now(app));
    atomic_write_json(&manifest_path, &manifest)
        .map_err(|_| FetchError("Could not write the Harvest export manifest".to_owned()))?;
    Ok(manifest)
}
