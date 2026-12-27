//! ActivityWatch connector (aw-server REST API), mapping rules and the review inbox.
//! Old code: `app/integrations/activitywatch.py`, `app/models/activitywatch_rule.py` and the
//! ActivityWatch routes of `app/routes/integrations.py`.

use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ts_rs::TS;
use twb_core::http;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{App, Change, Date, Error, Instant, Reader, Result, Tx, User};

use crate::providers;
use crate::providers::SyncResult;
use crate::store::{self, Integration};
use crate::sync::string_list;

pub const PATTERN_TYPES: &[&str] = &["app", "domain", "title_regex", "url_regex"];

#[derive(Debug, Clone, Serialize, TS)]
pub struct ActivityWatchRule {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub pattern_type: String,
    pub pattern_value: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub tags: Vec<String>,
    pub billable: bool,
    pub min_duration_seconds: Option<i64>,
    pub priority: i64,
    pub is_active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

fn opt_int<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<i64>, D::Error> {
    use serde::de::Error;
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| D::Error::custom("Enter a whole number.")),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| D::Error::custom("Enter a whole number.")),
        Some(_) => Err(D::Error::custom("Enter a whole number.")),
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RuleInput {
    pub name: Option<String>,
    pub pattern_type: Option<String>,
    pub pattern_value: Option<String>,
    #[serde(default, deserialize_with = "opt_int")]
    pub project_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_int")]
    pub task_id: Option<i64>,
    pub tags: Option<Value>,
    pub billable: Option<bool>,
    #[serde(default, deserialize_with = "opt_int")]
    pub min_duration_seconds: Option<i64>,
    #[serde(default, deserialize_with = "opt_int")]
    pub priority: Option<i64>,
    pub is_active: Option<bool>,
}

pub use twb_activity::store::PendingActivity;

#[derive(Debug, Clone, Serialize, TS)]
pub struct BucketsReply {
    pub buckets: Vec<String>,
}

fn rule_from_row(x: &Row) -> twb_core::rusqlite::Result<ActivityWatchRule> {
    let tags: Option<String> = x.get(7)?;
    Ok(ActivityWatchRule {
        id: x.get(0)?,
        user_id: x.get(1)?,
        name: x.get(2)?,
        pattern_type: x.get(3)?,
        pattern_value: x.get(4)?,
        project_id: x.get(5)?,
        task_id: x.get(6)?,
        tags: tags
            .as_deref()
            .and_then(|t| serde_json::from_str::<Vec<String>>(t).ok())
            .unwrap_or_default(),
        billable: x.get(8)?,
        min_duration_seconds: x.get(9)?,
        priority: x.get(10)?,
        is_active: x.get(11)?,
        created_at: x.get(12)?,
        updated_at: x.get(13)?,
    })
}

const RULE_COLUMNS: &str =
    "id, user_id, name, pattern_type, pattern_value, project_id, task_id, tags,
    billable, min_duration_seconds, priority, is_active, created_at, updated_at";

fn rule_tags(value: &Value) -> Vec<String> {
    match value {
        Value::Array(list) => list
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
            .filter(|s| !s.is_empty())
            .collect(),
        Value::String(s) => s
            .split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

pub fn list_rules(r: &Reader, user_id: i64) -> Result<Vec<ActivityWatchRule>> {
    let mut q = r.prepare(&format!(
        "SELECT {RULE_COLUMNS} FROM activitywatch_rules WHERE user_id = ?1 ORDER BY priority ASC, id ASC"
    ))?;
    let rows = q.query_map([user_id], rule_from_row)?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn find_rule(r: &Reader, id: i64) -> Result<Option<ActivityWatchRule>> {
    Ok(r.query_row(
        &format!("SELECT {RULE_COLUMNS} FROM activitywatch_rules WHERE id = ?1"),
        [id],
        rule_from_row,
    )
    .optional()?)
}

pub fn create_rule(tx: &Tx, user: &User, input: &RuleInput) -> Result<ActivityWatchRule> {
    let pattern_value = input
        .pattern_value
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_owned();
    if pattern_value.is_empty() {
        return Err(Error::field("pattern_value", "Pattern is required"));
    }
    let pattern_type = input
        .pattern_type
        .as_deref()
        .unwrap_or("app")
        .trim()
        .to_ascii_lowercase();
    if !PATTERN_TYPES.contains(&pattern_type.as_str()) {
        return Err(Error::field(
            "pattern_type",
            "Choose app, domain, title_regex or url_regex.",
        ));
    }
    if pattern_type.ends_with("_regex")
        && RegexBuilder::new(&pattern_value)
            .case_insensitive(true)
            .build()
            .is_err()
    {
        return Err(Error::field(
            "pattern_value",
            "This is not a valid pattern.",
        ));
    }
    let scope = user.scope(tx)?;
    if let Some(project_id) = input.project_id {
        let active: Option<String> = tx
            .query_row(
                "SELECT status FROM projects WHERE id = ?1",
                [project_id],
                |x| x.get(0),
            )
            .optional()?;
        if active.as_deref() != Some("active") || !scope.allows_project(project_id) {
            return Err(Error::field(
                "project_id",
                "Selected project not found or is not active.",
            ));
        }
    }
    if let Some(task_id) = input.task_id {
        let task: Option<Option<i64>> = tx
            .query_row(
                "SELECT project_id FROM tasks WHERE id = ?1",
                [task_id],
                |x| x.get(0),
            )
            .optional()?;
        let Some(task_project) = task else {
            return Err(Error::field("task_id", "Selected task was not found."));
        };
        if task_project.is_some_and(|pid| !scope.allows_project(pid)) {
            return Err(Error::field("task_id", "Selected task was not found."));
        }
    }
    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Rule")
        .chars()
        .take(120)
        .collect::<String>();
    let tags = input.tags.as_ref().map(rule_tags).unwrap_or_default();
    let billable = input.billable.unwrap_or(true);
    let min_duration = input.min_duration_seconds.filter(|v| *v > 0);
    let priority = input.priority.unwrap_or(100);
    let is_active = input.is_active.unwrap_or(true);
    let now = tx.now();
    tx.execute(
        "INSERT INTO activitywatch_rules (user_id, name, pattern_type, pattern_value, project_id, task_id,
             tags, billable, min_duration_seconds, priority, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
        params![
            user.id,
            name,
            pattern_type,
            pattern_value,
            input.project_id,
            input.task_id,
            if tags.is_empty() { None } else { Some(json!(tags).to_string()) },
            billable,
            min_duration,
            priority,
            is_active,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let rule = find_rule(tx, id)?.ok_or_else(|| Error::internal("rule vanished"))?;
    tx.log(Change::created("activitywatch_rule", id, &rule.name).after(&rule))?;
    Ok(rule)
}

pub fn delete_rule(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let rule = find_rule(tx, id)?.ok_or_else(|| Error::not_found("Rule not found"))?;
    if rule.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Rule not found"));
    }
    twb_activity::store::clear_pending_rule(tx, id)?;
    tx.execute("DELETE FROM activitywatch_rules WHERE id = ?1", [id])?;
    tx.log(Change::deleted("activitywatch_rule", id, &rule.name).before(&rule))?;
    Ok(())
}

fn rule_matches(rule: &ActivityWatchRule, app: &str, title: &str, url: &str) -> bool {
    let value = rule.pattern_value.trim();
    if value.is_empty() {
        return false;
    }
    match rule.pattern_type.to_ascii_lowercase().as_str() {
        "app" => app
            .to_ascii_lowercase()
            .contains(&value.to_ascii_lowercase()),
        "domain" => url
            .to_ascii_lowercase()
            .contains(&value.to_ascii_lowercase()),
        "title_regex" => RegexBuilder::new(value)
            .case_insensitive(true)
            .build()
            .map(|re| re.is_match(title))
            .unwrap_or(false),
        "url_regex" => RegexBuilder::new(value)
            .case_insensitive(true)
            .build()
            .map(|re| re.is_match(url))
            .unwrap_or(false),
        _ => false,
    }
}

fn match_rule(
    r: &Reader,
    user_id: i64,
    app: &str,
    title: &str,
    url: &str,
) -> Result<Option<ActivityWatchRule>> {
    for rule in list_rules(r, user_id)? {
        if rule.is_active && rule_matches(&rule, app, title, url) {
            return Ok(Some(rule));
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------- inbox

pub fn pending_inbox(r: &Reader, user_id: i64) -> Result<Vec<PendingActivity>> {
    twb_activity::store::pending_inbox(r, user_id)
}

fn find_pending(r: &Reader, id: i64) -> Result<Option<PendingActivity>> {
    twb_activity::store::find_pending(r, id)
}

pub fn approve_pending(tx: &Tx, user: &User, id: i64) -> Result<PendingActivity> {
    let item = find_pending(tx, id)?.ok_or_else(|| Error::not_found("Activity not found"))?;
    if item.user_id != user.id && !user.is_admin {
        return Err(Error::not_found("Activity not found"));
    }
    if item.status != "pending" {
        return Err(Error::conflict(
            "This activity is no longer waiting for review.",
        ));
    }
    let owner = User::load(tx, item.user_id)?
        .ok_or_else(|| Error::not_found("The person of this activity was not found."))?;
    if let Some(project_id) = item.suggested_project_id
        && !owner.scope(tx)?.allows_project(project_id)
    {
        return Err(Error::field(
            "project_id",
            "Selected project not found or is not active.",
        ));
    }
    let start = item.started_at;
    let end = start.add_seconds(item.duration_seconds.max(0));
    let mut entry = twb_time::store::NewEntry::new(start);
    entry.user_id = Some(item.user_id);
    entry.project_id = item.suggested_project_id;
    entry.task_id = item.suggested_task_id;
    entry.end_time = Some(end);
    entry.duration_seconds = Some(item.duration_seconds.max(0));
    entry.notes = item.notes.clone();
    entry.source = "auto".to_owned();
    entry.billable = Some(item.suggested_billable);
    entry.skip_requirements = true;
    entry.skip_overlap = true;
    twb_time::store::save_entry(tx, &owner, entry)?;
    twb_activity::store::set_pending_status(tx, user, id, "approved")
}

pub fn discard_pending(tx: &Tx, user: &User, id: i64) -> Result<PendingActivity> {
    twb_activity::store::set_pending_status(tx, user, id, "discarded")
}

// ---------------------------------------------------------------------------- aw-server calls

fn server_url(integration: &Integration) -> String {
    integration
        .config
        .get("server_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .trim_end_matches('/')
        .to_owned()
}

async fn get_json(app: &App, url: &str) -> Result<Value> {
    let reply = providers::send(app, http::Request::get(url)).await?;
    if !reply.ok() {
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_GATEWAY,
            "activitywatch_failed",
            format!("ActivityWatch API error: HTTP {}", reply.status),
        ));
    }
    reply.json()
}

pub async fn list_buckets(app: &App, integration: &Integration) -> Result<Vec<String>> {
    let base = server_url(integration);
    if base.is_empty() {
        return Err(Error::invalid(
            "ActivityWatch server_url is required in integration config.",
        ));
    }
    let data = get_json(app, &format!("{base}/api/0/buckets/")).await?;
    let mut out = Vec::new();
    match data {
        Value::Object(map) => out.extend(map.keys().cloned()),
        Value::Array(list) => {
            for item in list {
                if let Some(id) = item.as_str() {
                    out.push(id.to_owned());
                } else if let Some(id) = item.get("id").and_then(Value::as_str) {
                    out.push(id.to_owned());
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Saves the setup form of the per-user ActivityWatch integration and tests the connection.
pub async fn save_setup(
    app: &App,
    user: &User,
    input: &Value,
    allow_private: bool,
) -> Result<(Integration, crate::providers::TestResult)> {
    let server_raw = input
        .get("server_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if server_raw.is_empty() {
        return Err(Error::field(
            "server_url",
            "ActivityWatch server URL is required.",
        ));
    }
    let checked = http::check_url(&server_raw, allow_private).map_err(|e| {
        Error::field(
            "server_url",
            format!(
                "Server URL must be valid and must not target blocked hosts. {}",
                e.message
            ),
        )
    })?;
    let mut server = checked.as_str().trim_end_matches('/').to_owned();
    if !server.ends_with("/api/0") && server.ends_with("/api/0/") {
        server = server.trim_end_matches('/').to_owned();
    }
    let default_project_id = input.get("default_project_id").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    });
    if let Some(pid) = default_project_id {
        let user_c = user.clone();
        let ok = app
            .read(move |r| {
                let active: Option<String> = r
                    .query_row("SELECT status FROM projects WHERE id = ?1", [pid], |x| {
                        x.get(0)
                    })
                    .optional()?;
                let scope = user_c.scope(r)?;
                Ok(active.as_deref() == Some("active") && scope.allows_project(pid))
            })
            .await?;
        if !ok {
            return Err(Error::field(
                "default_project_id",
                "Selected project not found or is not active.",
            ));
        }
    }
    let lookback_days = input
        .get("lookback_days")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(7);
    if !(1..=90).contains(&lookback_days) {
        return Err(Error::field(
            "lookback_days",
            "Lookback days must be between 1 and 90.",
        ));
    }
    let interval = input
        .get("sync_interval")
        .and_then(Value::as_str)
        .unwrap_or("manual")
        .trim()
        .to_owned();
    let interval = if matches!(interval.as_str(), "manual" | "hourly" | "daily") {
        interval
    } else {
        "manual".to_owned()
    };
    let auto_sync = input
        .get("auto_sync")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let bucket_ids = match input.get("bucket_ids") {
        Some(Value::Array(list)) => json!(list),
        Some(Value::String(s)) if !s.trim().is_empty() => json!(s.trim()),
        _ => Value::Null,
    };
    let provider = "activitywatch";
    let user_id = user.id;
    let server_c = server.clone();
    let config = json!({
        "server_url": server_c,
        "default_project_id": default_project_id,
        "lookback_days": lookback_days,
        "bucket_ids": bucket_ids,
        "auto_sync": auto_sync,
        "sync_interval": interval,
    });
    let id = app
        .write(move |tx| {
            let row = store::ensure(tx, provider, "ActivityWatch", Some(user_id), false)?;
            store::save_config(tx, row.id, &config)?;
            Ok(row.id)
        })
        .await?;
    let integration = app
        .read(move |r| store::find_opened(r, id))
        .await?
        .ok_or_else(|| Error::internal("integration vanished"))?;
    let result = crate::providers::test_connection(app, &integration, None).await?;
    let active = result.success;
    let err = if active {
        None
    } else {
        Some(result.message.clone())
    };
    app.write(move |tx| store::set_active(tx, id, active, err.as_deref()))
        .await?;
    let integration = app
        .read(move |r| store::find(r, id))
        .await?
        .ok_or_else(|| Error::internal("integration vanished"))?;
    Ok((integration, result))
}

// ---------------------------------------------------------------------------- sync_data

fn hash16(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

struct ParsedEvent {
    bucket_id: String,
    start: Instant,
    dur_sec: i64,
    app: String,
    title: String,
    url: String,
    notes: String,
    external_uid: String,
    merge_key: String,
    /// The raw uid of this event, cut to 255 characters (the old form).
    raw_uid: String,
    /// The full identity of the first event of a merged run; a stable run uid comes from it.
    first_identity: String,
    /// The old uid of the first event (for links saved before the stable run uid).
    first_raw_uid: String,
    /// True when this run has more than one raw event.
    merged: bool,
}

/// A stable uid of a merged run: it does not change when the run grows, and it is short.
fn run_uid(first_identity: &str) -> String {
    format!("awrun-{}", hash16(first_identity))
}

pub async fn sync(app: &App, integration: &Integration, sync_type: &str) -> SyncResult {
    let Some(user_id) = integration.user_id else {
        return SyncResult::failed("ActivityWatch integration must be per-user.");
    };
    let base = server_url(integration);
    if base.is_empty() {
        return SyncResult::failed("server_url is required.");
    }
    let config = &integration.config;
    let lookback_days = config
        .get("lookback_days")
        .and_then(Value::as_i64)
        .unwrap_or(7)
        .clamp(1, 90);
    let default_project_id = config.get("default_project_id").and_then(Value::as_i64);
    let min_duration = config
        .get("min_duration_seconds")
        .and_then(Value::as_i64)
        .unwrap_or(30);
    let merge_gap = config
        .get("merge_gap_seconds")
        .and_then(Value::as_i64)
        .unwrap_or(120);
    let review_mode = config
        .get("review_mode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let default_billable = config
        .get("default_billable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let bucket_ids = string_list(config, "bucket_ids");
    let now = app.now();
    let start = if sync_type == "incremental" {
        integration
            .last_sync_at
            .unwrap_or_else(|| now.add_seconds(-lookback_days * 86400))
    } else {
        now.add_seconds(-lookback_days * 86400)
    };
    let start_iso = format!("{}.000Z", start.to_string().trim_end_matches('Z'));
    let end_iso = format!("{}.000Z", now.to_string().trim_end_matches('Z'));
    let all_buckets = match list_buckets(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(format!("Failed to list buckets: {}", e.message)),
    };
    let selected: Vec<String> = if !bucket_ids.is_empty() {
        let found: Vec<String> = bucket_ids
            .iter()
            .filter(|b| all_buckets.contains(b))
            .cloned()
            .collect();
        if found.is_empty() {
            let preview: Vec<String> = all_buckets.iter().take(5).cloned().collect();
            return SyncResult::failed(format!(
                "None of the configured bucket_ids exist. Available: {}{}",
                preview.join(", "),
                if all_buckets.len() > 5 { "..." } else { "" }
            ));
        }
        found
    } else {
        all_buckets
            .iter()
            .filter(|b| b.starts_with("aw-watcher-window_") || b.starts_with("aw-watcher-web_"))
            .cloned()
            .collect()
    };
    if selected.is_empty() {
        return SyncResult {
            success: true,
            message: "No aw-watcher-window or aw-watcher-web buckets found. Install and run ActivityWatch watchers.".to_owned(),
            synced_count: 0,
            synced_items: Some(0),
            imported: Some(0),
            skipped: Some(0),
            ..SyncResult::default()
        };
    }
    let mut parsed: Vec<ParsedEvent> = Vec::new();
    let mut skipped = 0i64;
    let mut errors: Vec<String> = Vec::new();
    for bucket_id in &selected {
        let url = format!(
            "{base}/api/0/buckets/{}/events?start={}&end={}&limit=5000",
            bucket_id,
            providers::url_encode(&start_iso),
            providers::url_encode(&end_iso)
        );
        let data = match get_json(app, &url).await {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("Bucket {bucket_id}: {}", e.message));
                continue;
            }
        };
        let events = data.as_array().cloned().unwrap_or_default();
        for ev in events {
            let Some(ts) = ev.get("timestamp").and_then(Value::as_str) else {
                skipped += 1;
                continue;
            };
            let Ok(event_start) = Instant::parse(ts) else {
                skipped += 1;
                continue;
            };
            let dur_sec = ev
                .get("duration")
                .and_then(|d| {
                    d.as_f64()
                        .or_else(|| d.as_str().and_then(|s| s.parse::<f64>().ok()))
                })
                .map(|d| d.trunc() as i64)
                .filter(|d| *d > 0)
                .unwrap_or(1);
            if dur_sec < min_duration {
                skipped += 1;
                continue;
            }
            let data = ev.get("data").cloned().unwrap_or_else(|| json!({}));
            let get = |key: &str| {
                data.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_owned()
            };
            let (app_name, title, url_value) = (get("app"), get("title"), get("url"));
            let notes = if !app_name.is_empty() && !title.is_empty() {
                format!("ActivityWatch: {app_name} - {title}")
            } else if !url_value.is_empty() && !title.is_empty() {
                format!("{url_value} - {title}")
            } else if !url_value.is_empty() {
                url_value.clone()
            } else if !app_name.is_empty() {
                format!("ActivityWatch: {app_name}")
            } else {
                "ActivityWatch: (no app/title)".to_owned()
            };
            let data_str = format!("{app_name}|{title}|{url_value}");
            let hash = hash16(&data_str);
            let first_identity = format!("{bucket_id}|{ts}|{dur_sec}|{hash}");
            let external_uid: String = first_identity.chars().take(255).collect();
            let merge_key = {
                let source = if !app_name.is_empty() {
                    app_name.clone()
                } else if !url_value.is_empty() {
                    url_value.clone()
                } else {
                    title.clone()
                };
                source.to_ascii_lowercase()
            };
            parsed.push(ParsedEvent {
                bucket_id: bucket_id.clone(),
                start: event_start,
                dur_sec,
                app: app_name,
                title,
                url: url_value,
                notes,
                raw_uid: external_uid.clone(),
                external_uid,
                merge_key,
                first_identity,
                first_raw_uid: String::new(),
                merged: false,
            });
        }
    }
    parsed.sort_by_key(|e| e.start.unix());
    let mut merged: Vec<ParsedEvent> = Vec::new();
    for ev in parsed {
        if let Some(prev) = merged.last_mut() {
            let prev_end = prev.start.unix() + prev.dur_sec;
            let gap = ev.start.unix() - prev_end;
            if !prev.merge_key.is_empty()
                && prev.merge_key == ev.merge_key
                && (0..=merge_gap).contains(&gap)
            {
                if !prev.merged {
                    prev.first_raw_uid = prev.raw_uid.clone();
                }
                prev.merged = true;
                prev.dur_sec = (ev.start.unix() + ev.dur_sec - prev.start.unix()).max(prev.dur_sec);
                // The run keeps the uid of its first event, so a longer run does not import twice.
                prev.external_uid = run_uid(&prev.first_identity);
                continue;
            }
        }
        merged.push(ev);
    }
    let mut imported = 0i64;
    for ev in merged {
        let duration = ev.dur_sec;
        let start_at = ev.start;
        let end_at = start_at.add_seconds(duration);
        let uid = ev.external_uid.clone();
        let legacy_prefix = if ev.merged {
            format!("{}+", ev.first_raw_uid)
        } else {
            String::new()
        };
        let legacy_uid = if ev.merged {
            ev.first_raw_uid.clone()
        } else {
            String::new()
        };
        let merged_run = ev.merged;
        let integration_id = integration.id;
        let notes = ev.notes.chars().take(5000).collect::<String>();
        let result: Result<bool> = app
            .write(move |tx| {
                let Some(owner) = User::load(tx, user_id)? else {
                    return Err(Error::not_found(
                        "The person of this integration was not found.",
                    ));
                };
                // Idempotency by the external link, and (in review mode) by a queued item.
                // A run saved under the old joined uid is found by its first event.
                let linked: Option<(i64, i64)> = tx
                    .query_row(
                        "SELECT id, time_entry_id FROM integration_external_event_links
                         WHERE integration_id = ?1
                           AND (external_uid = ?2
                                OR (?3 <> '' AND substr(external_uid, 1, length(?3)) = ?3)
                                OR (?4 <> '' AND external_uid = ?4))
                         ORDER BY id LIMIT 1",
                        params![integration_id, uid, legacy_prefix, legacy_uid],
                        |x| Ok((x.get(0)?, x.get(1)?)),
                    )
                    .optional()?;
                if let Some((link_id, entry_id)) = linked {
                    tx.execute(
                        "UPDATE integration_external_event_links SET external_uid = ?1
                         WHERE id = ?2 AND external_uid <> ?1",
                        params![uid, link_id],
                    )?;
                    // A longer run extends its entry instead of importing the overlap again.
                    if merged_run {
                        let old_dur: Option<i64> = tx
                            .query_row(
                                "SELECT duration_seconds FROM time_entries WHERE id = ?1",
                                [entry_id],
                                |x| x.get(0),
                            )
                            .optional()?;
                        if let Some(old_dur) = old_dur
                            && duration > old_dur
                        {
                            let mut actor = owner.clone();
                            if !twb_time::rules::may_edit_schedule(&actor, actor.id)
                                && let Some(admin_id) = tx
                                    .query_row(
                                        "SELECT id FROM users WHERE is_active = 1 AND role = 'admin' ORDER BY id LIMIT 1",
                                        [],
                                        |x| x.get::<_, i64>(0),
                                    )
                                    .optional()?
                                && let Some(admin) = User::load(tx, admin_id)?
                            {
                                actor = admin;
                            }
                            twb_time::store::change_entry(
                                tx,
                                &actor,
                                entry_id,
                                twb_time::store::EntryPatch {
                                    end_time: Some(end_at),
                                    skip_requirements: true,
                                    skip_overlap: true,
                                    ..Default::default()
                                },
                            )?;
                        }
                    }
                    return Ok(false);
                }
                let rule = match_rule(tx, user_id, &ev.app, &ev.title, &ev.url)?;
                if let Some(r) = &rule
                    && let Some(min) = r.min_duration_seconds
                    && duration < min
                {
                    return Ok(false);
                }
                let project_id = rule
                    .as_ref()
                    .and_then(|r| r.project_id)
                    .or(default_project_id);
                if let Some(pid) = project_id
                    && !owner.scope(tx)?.allows_project(pid)
                {
                    return Ok(false);
                }
                let task_id = rule.as_ref().and_then(|r| r.task_id);
                let billable = rule
                    .as_ref()
                    .map(|r| r.billable)
                    .unwrap_or(default_billable);
                if review_mode {
                    let queued = twb_activity::store::queue_pending(
                        tx,
                        twb_activity::store::NewPendingActivity {
                            user_id,
                            aw_bucket: Some(ev.bucket_id.clone()),
                            app_name: if ev.app.is_empty() {
                                None
                            } else {
                                Some(ev.app.clone())
                            },
                            title: if ev.title.is_empty() {
                                None
                            } else {
                                Some(ev.title.clone())
                            },
                            url: if ev.url.is_empty() {
                                None
                            } else {
                                Some(ev.url.clone())
                            },
                            started_at: start_at,
                            duration_seconds: duration,
                            matched_rule_id: rule.as_ref().map(|r| r.id),
                            suggested_project_id: project_id,
                            suggested_task_id: task_id,
                            suggested_billable: billable,
                            external_uid: Some(uid.clone()),
                            notes: if notes.is_empty() {
                                None
                            } else {
                                Some(notes.clone())
                            },
                        },
                    )?;
                    return Ok(queued);
                }
                let mut entry = twb_time::store::NewEntry::new(start_at);
                entry.user_id = Some(user_id);
                entry.project_id = project_id;
                entry.task_id = task_id;
                entry.end_time = Some(end_at);
                entry.duration_seconds = Some(duration);
                entry.notes = if notes.is_empty() {
                    None
                } else {
                    Some(notes.clone())
                };
                let tags: Option<String> = rule
                    .as_ref()
                    .filter(|r| !r.tags.is_empty())
                    .map(|r| r.tags.join(","));
                entry.tags = tags;
                entry.source = "auto".to_owned();
                entry.billable = Some(billable);
                entry.skip_requirements = true;
                entry.skip_overlap = true;
                let saved = twb_time::store::save_entry(tx, &owner, entry)?;
                tx.execute(
                    "INSERT INTO integration_external_event_links (integration_id, time_entry_id,
                         external_uid, external_href, created_at)
                     VALUES (?1, ?2, ?3, NULL, ?4)",
                    params![integration_id, saved.id, uid, tx.now()],
                )?;
                Ok(true)
            })
            .await;
        match result {
            Ok(true) => imported += 1,
            Ok(false) => skipped += 1,
            Err(e) => errors.push(format!("Commit event: {}", e.message)),
        }
    }
    let mut message = format!("Imported {imported} events, skipped {skipped}.");
    if !errors.is_empty() {
        message.push_str(&format!(" Errors: {}.", errors.len()));
    }
    SyncResult {
        success: true,
        message,
        synced_count: imported,
        synced_items: Some(imported),
        imported: Some(imported),
        skipped: Some(skipped),
        errors,
        ..SyncResult::default()
    }
}

/// Used by the settings page and tests to show the local date of an instant (office zone).
pub fn local_date(instant: Instant, user: &User, r: &Reader) -> Result<Date> {
    let zone = r.zone_of(user)?;
    Ok(instant.date_in(zone))
}
