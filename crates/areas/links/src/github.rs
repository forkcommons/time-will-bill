//! GitHub personal-access-token connector (`github_connector`): issues to tasks and webhooks.
//! Old code: `app/integrations/github_connector.py` and the GitHub routes of
//! `app/routes/integrations_webhooks.py`.

use crate::providers;
use serde_json::{Map, Value, json};
use twb_core::http;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Change, Error, Result, Tx, User};

use crate::store::{self, Integration};
use crate::sync;

pub const PROVIDER_KEY: &str = "github_connector";
pub const GITHUB_API: &str = "https://api.github.com";

pub fn token(integration: &Integration) -> Result<String> {
    Ok(integration
        .config
        .get("github_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned())
}

fn webhook_secret(integration: &Integration) -> String {
    integration
        .config
        .get("webhook_secret")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn active_github_integrations(r: &twb_core::Reader) -> Result<Vec<Integration>> {
    let ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM integrations WHERE provider = ?1 AND is_active = 1 ORDER BY id",
        )?;
        let rows = q.query_map([PROVIDER_KEY], |x| x.get::<_, i64>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        if let Some(found) = store::find_opened(r, id)? {
            out.push(found);
        }
    }
    Ok(out)
}

fn signature_matches(secret: &str, signature: &str, raw_body: &[u8]) -> bool {
    if secret.is_empty() || !signature.starts_with("sha256=") {
        return false;
    }
    let expected = crate::slack::hmac_hex(secret, raw_body);
    crate::slack::constant_eq(&expected, signature[7..].trim())
}

/// Saves the config of the GitHub connector from a JSON body (old `GitHubConnector.save_config`).
pub fn save_config(tx: &Tx, integration: &Integration, payload: &Value) -> Result<Integration> {
    let mut cfg = integration.config.clone();
    if !cfg.is_object() {
        cfg = json!({});
    }
    let map = cfg.as_object_mut().expect("object");
    for key in ["github_token", "webhook_secret"] {
        if let Some(text) = payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            map.insert(key.to_owned(), Value::String(text.to_owned()));
        }
    }
    for key in ["repo_owner", "repo_name", "label_filter"] {
        if let Some(value) = payload.get(key) {
            let text = value.as_str().map(str::trim).unwrap_or("").to_owned();
            map.insert(
                key.to_owned(),
                if text.is_empty() {
                    Value::Null
                } else {
                    Value::String(text)
                },
            );
        }
    }
    if let Some(value) = payload.get("default_project_id") {
        let parsed = value
            .as_i64()
            .or_else(|| value.as_str().and_then(|s| s.trim().parse::<i64>().ok()));
        map.insert(
            "default_project_id".to_owned(),
            parsed.map(Value::from).unwrap_or(Value::Null),
        );
    }
    if let Some(value) = payload.get("auto_start_timer") {
        map.insert(
            "auto_start_timer".to_owned(),
            Value::Bool(value.as_bool().unwrap_or(false)),
        );
    }
    let active = map
        .get("github_token")
        .and_then(Value::as_str)
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    store::save_config(tx, integration.id, &cfg)?;
    tx.execute(
        "UPDATE integrations SET is_active = ?2, updated_at = ?3 WHERE id = ?1",
        params![integration.id, active, tx.now()],
    )?;
    let updated = store::find_opened(tx, integration.id)?
        .ok_or_else(|| Error::not_found("Integration not found"))?;
    tx.log(
        Change::updated("integration", integration.id, &integration.name)
            .describe("GitHub connector settings saved"),
    )?;
    Ok(updated)
}

pub async fn status(app: &App, integration: &Integration) -> Value {
    let cfg = &integration.config;
    let has_token = cfg
        .get("github_token")
        .and_then(Value::as_str)
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    let base = crate::providers::app_base(app).await;
    json!({
        "ok": true,
        "connected": has_token && integration.is_active,
        "repo_owner": cfg.get("repo_owner").cloned().unwrap_or(Value::Null),
        "repo_name": cfg.get("repo_name").cloned().unwrap_or(Value::Null),
        "default_project_id": cfg.get("default_project_id").cloned().unwrap_or(Value::Null),
        "auto_start_timer": cfg.get("auto_start_timer").and_then(Value::as_bool).unwrap_or(false),
        "label_filter": cfg.get("label_filter").cloned().unwrap_or(Value::Null),
        "has_webhook_secret": !webhook_secret(integration).is_empty(),
        "webhook_url": format!("{base}/api/integrations/github/webhook"),
        "last_sync_at": integration.last_sync_at,
    })
}

fn priority_for_labels(labels: &[String]) -> twb_tasks::rules::Priority {
    for label in labels {
        match label.to_ascii_lowercase().as_str() {
            "bug" | "critical" => return twb_tasks::rules::Priority::High,
            "enhancement" => return twb_tasks::rules::Priority::Medium,
            _ => {}
        }
    }
    twb_tasks::rules::Priority::Low
}

fn labels_of(issue: &Value) -> Vec<String> {
    issue
        .get("labels")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|l| l.get("name").and_then(Value::as_str))
                .map(|s| s.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

async fn actor_for(app: &App, integration: &Integration) -> Result<User> {
    let integration_c = integration.clone();
    app.write(move |tx| {
        let id = sync::resolve_actor_id(tx, &integration_c)?;
        User::load(tx, id)?.ok_or_else(|| Error::not_found("No user for the imported task."))
    })
    .await
}

async fn create_issue_task(
    app: &App,
    integration: &Integration,
    issue: &Value,
    project_id: i64,
) -> Result<i64> {
    let number = issue.get("number").and_then(Value::as_i64).unwrap_or(0);
    let title = issue
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Issue")
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    let body = issue
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(2000)
        .collect::<String>();
    let labels = labels_of(issue);
    let priority = priority_for_labels(&labels);
    let external_ref = format!("github_issue_{number}");
    let actor = actor_for(app, integration).await?;
    let issue_id = issue.get("id").cloned().unwrap_or(Value::Null);
    app.write(move |tx| {
        let task_id = sync::ensure_task(
            tx,
            &actor,
            project_id,
            PROVIDER_KEY,
            &external_ref,
            &title,
            if body.is_empty() { None } else { Some(&body) },
            "todo",
            json!({"issue_number": number, "issue_id": issue_id}),
        )?;
        twb_tasks::store::update_task(
            tx,
            &actor,
            task_id,
            twb_tasks::store::TaskEdit {
                priority: Some(priority),
                ..Default::default()
            },
        )?;
        Ok(task_id)
    })
    .await
}

fn find_connector_task_id(
    r: &twb_core::Reader,
    external_ref: &str,
    project_id: i64,
) -> Result<Option<i64>> {
    let found: Option<i64> = r
        .query_row(
            "SELECT l.entity_id FROM integration_object_links l JOIN tasks k ON k.id = l.entity_id
             WHERE l.provider = ?1 AND l.entity_type = 'task' AND l.external_id = ?2
               AND k.project_id = ?3
             ORDER BY l.id LIMIT 1",
            params![PROVIDER_KEY, external_ref, project_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found)
}

/// `POST /api/integrations/github/sync` of the PAT connector.
pub async fn sync(app: &App, integration: &Integration) -> crate::providers::SyncResult {
    let token = match token(integration) {
        Ok(t) => t,
        Err(e) => return crate::providers::SyncResult::failed(e.message),
    };
    if !integration.is_active || token.is_empty() {
        return crate::providers::SyncResult::failed("Integration not configured");
    }
    let owner = integration
        .config
        .get("repo_owner")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let repo = integration
        .config
        .get("repo_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let project_id = integration
        .config
        .get("default_project_id")
        .and_then(Value::as_i64);
    let label_filter = integration
        .config
        .get("label_filter")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if owner.is_empty() || repo.is_empty() {
        return crate::providers::SyncResult::failed("repo_owner and repo_name are required");
    }
    let Some(project_id) = project_id else {
        return crate::providers::SyncResult::failed("default_project_id is required");
    };
    let url = format!("{GITHUB_API}/repos/{owner}/{repo}/issues?state=open&per_page=50");
    let req = http::Request::get(url)
        .header("authorization", format!("token {token}"))
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "TimeWillBill-GitHubConnector");
    let issues: Vec<Value> = match providers::send(app, req).await {
        Ok(reply) if reply.status == 200 => reply.json().unwrap_or_default(),
        Ok(reply) => {
            return crate::providers::SyncResult::failed(format!(
                "GitHub returned HTTP {}",
                reply.status
            ));
        }
        Err(_) => return crate::providers::SyncResult::failed("GitHub request failed"),
    };
    let mut synced = 0i64;
    let mut skipped = 0i64;
    let mut errors = Vec::new();
    for issue in issues {
        if issue.get("pull_request").is_some() {
            skipped += 1;
            continue;
        }
        let Some(number) = issue.get("number").and_then(Value::as_i64) else {
            skipped += 1;
            continue;
        };
        let labels = labels_of(&issue);
        if let Some(filter) = &label_filter
            && !labels.iter().any(|l| l == filter)
        {
            skipped += 1;
            continue;
        }
        let external_ref = format!("github_issue_{number}");
        let exists = match app
            .read({
                let external_ref = external_ref.clone();
                move |r| find_connector_task_id(r, &external_ref, project_id)
            })
            .await
        {
            Ok(found) => found.is_some(),
            Err(e) => {
                errors.push(format!("#{number}: {}", e.message));
                continue;
            }
        };
        if exists {
            skipped += 1;
            continue;
        }
        match create_issue_task(app, integration, &issue, project_id).await {
            Ok(_) => synced += 1,
            Err(e) => errors.push(format!("#{number}: failed to create task: {}", e.message)),
        }
    }
    let mut ok = errors.is_empty();
    if let Err(e) = app
        .write({
            let id = integration.id;
            let message = if ok {
                None
            } else {
                Some("Some issues could not be saved")
            };
            move |tx| store::set_sync_result(tx, id, ok, message)
        })
        .await
    {
        ok = false;
        errors.push(format!("The sync result could not be saved: {}", e.message));
    }
    crate::providers::SyncResult {
        success: ok,
        message: if errors.is_empty() {
            format!("Sync completed. Synced {synced} issues.")
        } else {
            format!(
                "Sync completed with {} error(s). Synced {synced} issues.",
                errors.len()
            )
        },
        synced_count: synced,
        synced_items: Some(synced),
        skipped: Some(skipped),
        errors,
        ..crate::providers::SyncResult::default()
    }
}

/// Processes one webhook delivery for a given connector row (old `handle_webhook`).
pub async fn handle_webhook(
    app: &App,
    integration: &Integration,
    payload: &Value,
    headers: &axum_headers::Headers,
    raw_body: &[u8],
) -> (u16, Value) {
    if !integration.is_active {
        return (
            200,
            json!({"ok": false, "error": "Integration not configured"}),
        );
    }
    let signature = headers.get("x-hub-signature-256").unwrap_or("");
    let event_type = headers.get("x-github-event").unwrap_or("");
    let secret = webhook_secret(integration);
    if secret.is_empty() {
        return (
            401,
            json!({"ok": false, "error": "Webhook secret not configured"}),
        );
    }
    if signature.is_empty() || !signature.starts_with("sha256=") {
        return (
            401,
            json!({"ok": false, "error": "Missing or malformed signature"}),
        );
    }
    if !signature_matches(&secret, signature, raw_body) {
        return (401, json!({"ok": false, "error": "Invalid signature"}));
    }
    if event_type == "ping" {
        return (200, json!({"ok": true, "message": "Webhook received"}));
    }
    if event_type != "issues" {
        return (
            422,
            json!({"ok": false, "error": format!("Unhandled event: {event_type}")}),
        );
    }
    let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
    let issue = payload.get("issue").cloned().unwrap_or_else(|| json!({}));
    let number = issue.get("number").and_then(Value::as_i64);
    if action.is_empty() || number.is_none() {
        return (
            400,
            json!({"ok": false, "error": "Malformed issue payload"}),
        );
    }
    let number = number.unwrap_or(0);
    match action {
        "opened" => {
            let Some(project_id) = integration
                .config
                .get("default_project_id")
                .and_then(Value::as_i64)
            else {
                return (
                    200,
                    json!({"ok": false, "error": "default_project_id not set"}),
                );
            };
            let external_ref = format!("github_issue_{number}");
            let existing = match app
                .read({
                    let external_ref = external_ref.clone();
                    move |r| find_connector_task_id(r, &external_ref, project_id)
                })
                .await
            {
                Ok(found) => found,
                Err(e) => return (200, json!({"ok": false, "error": e.message})),
            };
            if let Some(task_id) = existing {
                return (
                    200,
                    json!({"ok": true, "skipped": true, "task_id": task_id}),
                );
            }
            match create_issue_task(app, integration, &issue, project_id).await {
                Ok(task_id) => (200, json!({"ok": true, "task_id": task_id})),
                Err(e) => (200, json!({"ok": false, "error": e.message})),
            }
        }
        "assigned" => {
            let auto = integration
                .config
                .get("auto_start_timer")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !auto {
                return (
                    200,
                    json!({"ok": true, "skipped": "auto_start_timer disabled"}),
                );
            }
            let assignee = payload
                .get("assignee")
                .or_else(|| issue.get("assignee"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let login = assignee
                .get("login")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if login.is_empty() {
                return (200, json!({"ok": true, "skipped": "no assignee login"}));
            }
            let login_lower = login.to_ascii_lowercase();
            let user_id = app
                .read(move |r| {
                    let mut q = r.prepare(
                        "SELECT id, github_username FROM users WHERE github_username IS NOT NULL AND github_username <> '' ORDER BY id",
                    )?;
                    let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
                    for row in rows {
                        let (id, name) = row?;
                        if name.trim().to_ascii_lowercase() == login_lower {
                            return Ok(Some(id));
                        }
                    }
                    Ok(None)
                })
                .await
                .unwrap_or(None);
            let Some(user_id) = user_id else {
                return (
                    200,
                    json!({"ok": true, "skipped": format!("no Time Will Bill user mapped to '{login}'")}),
                );
            };
            let Some(project_id) = integration
                .config
                .get("default_project_id")
                .and_then(Value::as_i64)
            else {
                return (
                    200,
                    json!({"ok": false, "error": "default_project_id not set"}),
                );
            };
            let title = issue
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(160)
                .collect::<String>();
            let notes = format!("GitHub issue #{number}: {title}");
            let result = app
                .write(move |tx| {
                    let user = User::load(tx, user_id)?
                        .ok_or_else(|| Error::not_found("User not found"))?;
                    twb_time::store::start_timer(
                        tx,
                        &user,
                        Some(project_id),
                        None,
                        None,
                        Some(notes.clone()),
                        None,
                        None,
                    )
                })
                .await;
            match result {
                Ok(_) => (200, json!({"ok": true, "result": "Timer started"})),
                Err(e) => (200, json!({"ok": false, "error": e.message})),
            }
        }
        "closed" => {
            let external_ref = format!("github_issue_{number}");
            let Some(project_id) = integration
                .config
                .get("default_project_id")
                .and_then(Value::as_i64)
            else {
                return (200, json!({"ok": true, "skipped": "task not found"}));
            };
            let found = match app
                .read({
                    let external_ref = external_ref.clone();
                    move |r| find_connector_task_id(r, &external_ref, project_id)
                })
                .await
            {
                Ok(found) => found,
                Err(e) => return (200, json!({"ok": false, "error": e.message})),
            };
            let Some(task_id) = found else {
                return (200, json!({"ok": true, "skipped": "task not found"}));
            };
            let actor = match actor_for(app, integration).await {
                Ok(a) => a,
                Err(e) => return (200, json!({"ok": false, "error": e.message})),
            };
            let result = app
                .write(move |tx| {
                    twb_tasks::store::update_task(
                        tx,
                        &actor,
                        task_id,
                        twb_tasks::store::TaskEdit {
                            status: Some("done".to_owned()),
                            ..Default::default()
                        },
                    )
                })
                .await;
            match result {
                Ok(_) => (200, json!({"ok": true, "task_id": task_id})),
                Err(e) => (200, json!({"ok": false, "error": e.message})),
            }
        }
        other => (
            422,
            json!({"ok": false, "error": format!("Unhandled action: {other}")}),
        ),
    }
}

/// `POST /api/integrations/github/webhook`: tries every active connector until one signature fits.
pub async fn webhook_route(
    app: &App,
    payload: &Value,
    headers: &axum_headers::Headers,
    raw_body: &[u8],
) -> (u16, Value) {
    let integrations = app
        .read(active_github_integrations)
        .await
        .unwrap_or_default();
    let signature = headers.get("x-hub-signature-256").unwrap_or("");
    for integration in integrations {
        let secret = webhook_secret(&integration);
        if !secret.is_empty() && signature_matches(&secret, signature, raw_body) {
            return handle_webhook(app, &integration, payload, headers, raw_body).await;
        }
        // An integration with no secret configured cannot authenticate a delivery.
        if secret.is_empty() && signature.is_empty() {
            continue;
        }
    }
    (
        401,
        json!({"ok": false, "error": "No matching GitHub integration"}),
    )
}

/// The headers of a request, with case-insensitive names.
pub mod axum_headers {
    use std::collections::HashMap;

    #[derive(Debug, Clone, Default)]
    pub struct Headers(HashMap<String, String>);

    impl Headers {
        pub fn from_map(headers: &twb_core::axum::http::HeaderMap) -> Headers {
            let mut map = HashMap::new();
            for (name, value) in headers.iter() {
                if let Ok(text) = value.to_str() {
                    map.insert(name.as_str().to_ascii_lowercase(), text.to_owned());
                }
            }
            Headers(map)
        }

        pub fn get(&self, name: &str) -> Option<&str> {
            self.0.get(&name.to_ascii_lowercase()).map(String::as_str)
        }
    }
}

#[allow(dead_code)]
fn _unused(_: &Map<String, Value>) {}
