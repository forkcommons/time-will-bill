//! `sync_data` of the connectors: what each service sends or receives.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use twb_core::http;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::providers::{self, SyncResult};
use crate::store::{self, Credentials, Integration};

// ---------------------------------------------------------------------------- sync config helpers

pub fn flag(config: &Value, key: &str, default: bool) -> bool {
    config.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub fn text(config: &Value, key: &str) -> String {
    config
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub fn string_list(config: &Value, key: &str) -> Vec<String> {
    match config.get(key) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.starts_with('[')
                && let Ok(Value::Array(list)) = serde_json::from_str::<Value>(trimmed)
            {
                return list
                    .iter()
                    .filter_map(|v| v.as_str().map(|x| x.trim().to_owned()))
                    .filter(|x| !x.is_empty())
                    .collect();
            }
            s.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        }
        _ => Vec::new(),
    }
}

pub fn export_enabled(config: &Value, provider: &str) -> bool {
    let default = format!("timetracker_to_{provider}");
    let direction = config
        .get("sync_direction")
        .and_then(Value::as_str)
        .unwrap_or(&default);
    direction == default || direction == "bidirectional"
}

pub fn should_sync_invoices(config: &Value, sync_type: &str) -> bool {
    if config.get("sync_invoices").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let items = string_list(config, "sync_items");
    if !items.is_empty() && !items.iter().any(|i| i == "invoices") {
        return false;
    }
    matches!(sync_type, "full" | "invoices" | "incremental")
}

pub fn should_sync_expenses(config: &Value, sync_type: &str) -> bool {
    if config.get("sync_expenses").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let items = string_list(config, "sync_items");
    if !items.is_empty() && !items.iter().any(|i| i == "expenses") {
        return false;
    }
    matches!(sync_type, "full" | "expenses" | "incremental")
}

pub fn should_sync_time_entries(config: &Value, sync_type: &str) -> bool {
    if !flag(config, "sync_time_entries", false) {
        return false;
    }
    let items = string_list(config, "sync_items");
    if !items.is_empty() && !items.iter().any(|i| i == "time_entries" || i == "time") {
        return false;
    }
    matches!(sync_type, "full" | "time_entries" | "time" | "incremental")
}

pub fn sync_window_start(config: &Value, days: i64, now: Instant) -> Instant {
    let window_days = config
        .get("sync_window_days")
        .and_then(Value::as_i64)
        .unwrap_or(days);
    now.add_seconds(-window_days.max(1) * 86400)
}

// ---------------------------------------------------------------------------- refs to external rows

/// The old program kept refs in `integration_metadata`; the new program keeps them in
/// `integration_object_links`. Both are read.
pub fn object_ref(
    r: &Reader,
    provider: &str,
    entity_type: &str,
    entity_id: i64,
    old_meta: Option<&str>,
    old_key: &str,
) -> Result<Option<String>> {
    if let Some(found) = store::integration_ref(old_meta, provider, old_key) {
        return Ok(Some(found));
    }
    let found: Option<String> = r
        .query_row(
            "SELECT external_id FROM integration_object_links
             WHERE provider = ?1 AND entity_type = ?2 AND entity_id = ?3",
            params![provider, entity_type, entity_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found)
}

pub fn save_object_ref(
    tx: &Tx,
    provider: &str,
    entity_type: &str,
    entity_id: i64,
    external_id: &str,
) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO integration_object_links (provider, entity_type, entity_id, external_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT(provider, entity_type, entity_id)
         DO UPDATE SET external_id = excluded.external_id, updated_at = excluded.updated_at",
        params![provider, entity_type, entity_id, external_id, now],
    )?;
    Ok(())
}

/// The placeholder saved before a call that makes a row in another program.
const PENDING_REF: &str = "pending";

pub fn is_pending_ref(value: &str) -> bool {
    value == PENDING_REF
}

/// Saves a mark before a call that makes a row in another program. `false` when a real external
/// id is already saved, so the caller must not call again.
pub fn begin_external(tx: &Tx, provider: &str, entity_type: &str, entity_id: i64) -> Result<bool> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO integration_object_links (provider, entity_type, entity_id, external_id, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT(provider, entity_type, entity_id)
         DO UPDATE SET updated_at = excluded.updated_at
         WHERE integration_object_links.external_id = ?4",
        params![provider, entity_type, entity_id, PENDING_REF, now],
    )?;
    let current: Option<String> = tx
        .query_row(
            "SELECT external_id FROM integration_object_links
             WHERE provider = ?1 AND entity_type = ?2 AND entity_id = ?3",
            params![provider, entity_type, entity_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(current.as_deref().is_none_or(is_pending_ref))
}

/// Our own number for a Xero create call, so that a retry after a lost reply cannot make a
/// second invoice, receipt, claim or time entry (Xero documents the `Idempotency-Key` header).
fn xero_idempotency_key(integration_id: i64, entity: &str, id: i64) -> String {
    format!("twb-{integration_id}-xero-{entity}-{id}")
}

async fn save_mapping(
    app: &App,
    integration: &Integration,
    outer: &str,
    key: &str,
    value: Value,
) -> Result<()> {
    let id = integration.id;
    let outer = outer.to_owned();
    let key = key.to_owned();
    app.write(move |tx| {
        let current =
            store::find_opened(tx, id)?.ok_or_else(|| Error::not_found("Integration not found"))?;
        let mut cfg = current.config.clone();
        if let Some(map) = cfg.as_object_mut() {
            let entry = map.entry(outer.clone()).or_insert_with(|| json!({}));
            if !entry.is_object() {
                *entry = json!({});
            }
            if let Some(obj) = entry.as_object_mut() {
                obj.insert(key.clone(), value.clone());
            }
        }
        store::save_config(tx, id, &cfg)
    })
    .await
}

// ---------------------------------------------------------------------------- sync context (old integration_sync_context)

fn integration_import_client_name(tx: &Tx) -> String {
    let raw: String = tx
        .setting::<String>("integration_import_client_name")
        .unwrap_or_default();
    let name = raw.trim().to_owned();
    if name.is_empty() {
        "Integration imports".to_owned()
    } else {
        name
    }
}

/// The person who owns imported rows and the client for imported projects.
pub fn resolve_actor_id(tx: &Tx, integration: &Integration) -> Result<i64> {
    if let Some(id) = integration.user_id {
        return Ok(id);
    }
    let raw: String = tx
        .setting::<String>("integration_sync_user_id")
        .unwrap_or_default();
    if let Ok(id) = raw.trim().parse::<i64>() {
        let active: Option<bool> = tx
            .query_row("SELECT is_active FROM users WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?;
        if active == Some(true) {
            return Ok(id);
        }
    }
    if let Some(id) = tx
        .query_row(
            "SELECT id FROM users WHERE role = 'admin' AND is_active = 1 ORDER BY id LIMIT 1",
            [],
            |x| x.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    tx.query_row(
        "SELECT id FROM users WHERE is_active = 1 ORDER BY id LIMIT 1",
        [],
        |x| x.get::<_, i64>(0),
    )
    .optional()?
    .ok_or_else(|| {
        Error::invalid(
            "No active user found to attribute imported tasks to. Create a user or set the integration sync user.",
        )
    })
}

fn ensure_context_in(tx: &Tx, integration: &Integration) -> Result<(User, i64)> {
    let actor_id = resolve_actor_id(tx, integration)?;
    let actor = User::load(tx, actor_id)?
        .ok_or_else(|| Error::invalid("No active user found to attribute imported tasks to."))?;
    let name = integration_import_client_name(tx);
    let existing: Option<i64> = tx
        .query_row("SELECT id FROM clients WHERE name = ?1", [&name], |x| {
            x.get(0)
        })
        .optional()?;
    let client_id = match existing {
        Some(id) => id,
        None => {
            let client = twb_clients::store::create(
                tx,
                &actor,
                twb_clients::store::NewClient {
                    name: name.clone(),
                    ..Default::default()
                },
            )?;
            client.id
        }
    };
    Ok((actor, client_id))
}

/// Resolves the actor user and makes sure the import client exists. Run before network calls.
pub async fn sync_context(app: &App, integration: &Integration) -> Result<(User, i64)> {
    let integration = integration.clone();
    app.write(move |tx| ensure_context_in(tx, &integration))
        .await
}

fn project_integration_ref(
    tx: &Tx,
    client_id: i64,
    source: &str,
    reference: &str,
) -> Result<Option<i64>> {
    let mut q =
        tx.prepare("SELECT id, custom_fields FROM projects WHERE client_id = ?1 ORDER BY id")?;
    let rows = q.query_map([client_id], |x| {
        Ok((x.get::<_, i64>(0)?, x.get::<_, Option<String>>(1)?))
    })?;
    for row in rows {
        let (id, fields) = row?;
        let value: Value = fields
            .as_deref()
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_else(|| json!({}));
        let block = value.get("integration");
        if block.and_then(|b| b.get("source")).and_then(Value::as_str) == Some(source)
            && block.and_then(|b| b.get("ref")).and_then(Value::as_str) == Some(reference)
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Finds or creates a project of the import client with the integration marker.
pub fn ensure_project(
    tx: &Tx,
    actor: &User,
    client_id: i64,
    source: &str,
    reference: &str,
    display_name: &str,
    description: Option<&str>,
) -> Result<i64> {
    let custom = json!({"integration": {"source": source, "ref": reference}});
    let found = project_integration_ref(tx, client_id, source, reference)?;
    if let Some(id) = found {
        let name: String = tx.query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
            x.get(0)
        })?;
        let desc: Option<String> = tx.query_row(
            "SELECT description FROM projects WHERE id = ?1",
            [id],
            |x| x.get(0),
        )?;
        if name != display_name || description.is_some_and(|d| desc.as_deref() != Some(d)) {
            twb_projects::store::update(
                tx,
                actor,
                id,
                twb_projects::store::Edit {
                    name: Some(display_name.to_owned()),
                    description: description.map(|d| Some(d.to_owned())),
                    custom_fields: Some(Some(custom)),
                    ..Default::default()
                },
            )?;
        }
        return Ok(id);
    }
    if let Some(id) = tx
        .query_row(
            "SELECT id FROM projects WHERE client_id = ?1 AND name = ?2 ORDER BY id LIMIT 1",
            params![client_id, display_name],
            |x| x.get::<_, i64>(0),
        )
        .optional()?
    {
        twb_projects::store::update(
            tx,
            actor,
            id,
            twb_projects::store::Edit {
                description: description.map(|d| Some(d.to_owned())),
                custom_fields: Some(Some(custom)),
                ..Default::default()
            },
        )?;
        return Ok(id);
    }
    let created = twb_projects::store::create(
        tx,
        actor,
        twb_projects::store::NewProject {
            name: display_name.chars().take(200).collect(),
            client_id: Some(client_id),
            quote_id: None,
            description: description.map(str::to_owned),
            billing_type: None,
            billable: None,
            is_fixed_fee: None,
            hourly_rate: None,
            billing_ref: None,
            code: None,
            status: Some(twb_projects::rules::Status::Active),
            estimated_hours: None,
            budget_amount: None,
            budget_threshold_percent: None,
            color: None,
            custom_fields: Some(custom),
        },
    )?;
    Ok(created.id)
}

fn task_integration_ref(
    tx: &Tx,
    source: &str,
    reference: &str,
    project_id: i64,
) -> Result<Option<i64>> {
    let found: Option<i64> = tx
        .query_row(
            "SELECT l.entity_id FROM integration_object_links l JOIN tasks k ON k.id = l.entity_id
             WHERE l.provider = ?1 AND l.entity_type = 'task' AND l.external_id = ?2
               AND k.project_id = ?3
             ORDER BY l.id LIMIT 1",
            params![source, reference, project_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found)
}

/// Finds or creates a task that carries the integration marker in `integration_object_links`.
#[allow(clippy::too_many_arguments)]
pub fn ensure_task(
    tx: &Tx,
    actor: &User,
    project_id: i64,
    source: &str,
    reference: &str,
    name: &str,
    description: Option<&str>,
    status: &str,
    _extra: Value,
) -> Result<i64> {
    let name: String = name.chars().take(200).collect();
    let description = description.map(str::to_owned);
    if let Some(id) = task_integration_ref(tx, source, reference, project_id)? {
        twb_tasks::store::update_task(
            tx,
            actor,
            id,
            twb_tasks::store::TaskEdit {
                name: Some(name),
                description: Some(description),
                status: Some(status.to_owned()),
                ..Default::default()
            },
        )?;
        return Ok(id);
    }
    let created = twb_tasks::store::create_task(
        tx,
        actor,
        twb_tasks::store::NewTask {
            name,
            project_id,
            description,
            priority: twb_tasks::rules::Priority::Medium,
            status: Some(status.to_owned()),
            estimated_hours: None,
            hourly_rate: None,
            due_date: None,
            assignee_ids: Vec::new(),
            tags: None,
            color: None,
            milestone_id: None,
            default_billable: twb_tasks::rules::DefaultBillable::Project,
            custom_fields: None,
            created_by: Some(actor.id),
        },
    )?;
    save_object_ref(tx, source, "task", created.id, reference)?;
    Ok(created.id)
}

// ---------------------------------------------------------------------------- invoices, expenses, time

pub(crate) struct InvoiceRow {
    pub id: i64,
    pub invoice_number: String,
    pub client_id: i64,
    pub client_name: String,
    pub issue_date: Date,
    pub due_date: Date,
    pub subtotal: Dec4,
    pub total_amount: Dec4,
    pub notes: Option<String>,
    pub status: String,
    pub meta: Option<String>,
    pub items: Vec<ItemRow>,
}

pub(crate) struct ItemRow {
    pub id: i64,
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
}

pub(crate) fn load_invoice(r: &Reader, id: i64) -> Result<Option<InvoiceRow>> {
    let row = r
        .query_row(
            "SELECT i.id, i.invoice_number, i.client_id, coalesce(c.name, i.client_name), i.issue_date,
                    i.due_date, i.subtotal, i.total_amount, i.notes, i.status, i.integration_metadata
             FROM invoices i LEFT JOIN clients c ON c.id = i.client_id WHERE i.id = ?1",
            [id],
            |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, i64>(2)?,
                    x.get::<_, String>(3)?,
                    x.get::<_, Date>(4)?,
                    x.get::<_, Date>(5)?,
                    x.get::<_, Dec4>(6)?,
                    x.get::<_, Dec4>(7)?,
                    x.get::<_, Option<String>>(8)?,
                    x.get::<_, String>(9)?,
                    x.get::<_, Option<String>>(10)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        invoice_number,
        client_id,
        client_name,
        issue_date,
        due_date,
        subtotal,
        total_amount,
        notes,
        status,
        meta,
    )) = row
    else {
        return Ok(None);
    };
    let mut q = r.prepare(
        "SELECT id, coalesce(description, ''), quantity, unit_price FROM invoice_items
         WHERE invoice_id = ?1 ORDER BY position, id",
    )?;
    let items = q
        .query_map([id], |x| {
            Ok(ItemRow {
                id: x.get(0)?,
                description: x.get(1)?,
                quantity: x.get(2)?,
                unit_price: x.get(3)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(Some(InvoiceRow {
        id,
        invoice_number,
        client_id,
        client_name,
        issue_date,
        due_date,
        subtotal,
        total_amount,
        notes,
        status,
        meta,
        items,
    }))
}

fn invoice_ids(r: &Reader, since: Instant) -> Result<Vec<i64>> {
    let mut q = r.prepare(
        "SELECT id FROM invoices WHERE status IN ('sent', 'paid') AND created_at >= ?1 ORDER BY issue_date, id",
    )?;
    let rows = q.query_map([since], |x| x.get::<_, i64>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

struct ExpenseRow {
    id: i64,
    amount: Dec4,
    category: Option<String>,
    vendor: Option<String>,
    description: Option<String>,
    expense_date: Date,
    meta: Option<String>,
}

fn load_expense(r: &Reader, id: i64) -> Result<Option<ExpenseRow>> {
    let row = r
        .query_row(
            "SELECT id, amount, category, vendor, description, expense_date, integration_metadata
             FROM expenses WHERE id = ?1",
            [id],
            |x| {
                Ok(ExpenseRow {
                    id: x.get(0)?,
                    amount: x.get(1)?,
                    category: x.get(2)?,
                    vendor: x.get(3)?,
                    description: x.get(4)?,
                    expense_date: x.get(5)?,
                    meta: x.get(6)?,
                })
            },
        )
        .optional()?;
    Ok(row)
}

fn expense_ids(r: &Reader, since: Date, approved_only: bool) -> Result<Vec<i64>> {
    let sql = if approved_only {
        "SELECT id FROM expenses WHERE expense_date >= ?1 AND status = 'approved' ORDER BY expense_date, id"
    } else {
        "SELECT id FROM expenses WHERE expense_date >= ?1 ORDER BY expense_date, id"
    };
    let mut q = r.prepare(sql)?;
    let rows = q.query_map([since], |x| x.get::<_, i64>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

struct TimeRow {
    id: i64,
    user_id: i64,
    project_id: Option<i64>,
    start_time: Instant,
    work_date: Date,
    duration_seconds: i64,
    notes: Option<String>,
}

fn time_entry_ids(r: &Reader, since: Instant) -> Result<Vec<i64>> {
    let mut q = r.prepare(
        "SELECT id FROM time_entries WHERE end_time IS NOT NULL AND start_time >= ?1 ORDER BY start_time, id LIMIT 500",
    )?;
    let rows = q.query_map([since], |x| x.get::<_, i64>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

fn load_time(r: &Reader, id: i64) -> Result<Option<TimeRow>> {
    Ok(r.query_row(
        "SELECT id, user_id, project_id, start_time, work_date, coalesce(duration_seconds, 0), notes
         FROM time_entries WHERE id = ?1 AND end_time IS NOT NULL",
        [id],
        |x| {
            Ok(TimeRow {
                id: x.get(0)?,
                user_id: x.get(1)?,
                project_id: x.get(2)?,
                start_time: x.get(3)?,
                work_date: x.get(4)?,
                duration_seconds: x.get(5)?,
                notes: x.get(6)?,
            })
        },
    )
    .optional()?)
}

fn config_map(config: &Value, key: &str) -> HashMap<String, String> {
    config
        .get(key)
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| {
                    let text = match v {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    (k.clone(), text)
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn record_error(
    app: &App,
    connector: &str,
    entity_type: &str,
    entity_id: Option<i64>,
    message: &str,
) {
    let connector = connector.to_owned();
    let entity_type = entity_type.to_owned();
    let message = message.to_owned();
    if let Err(e) = app
        .write(move |tx| {
            store::record_sync_error(tx, &connector, &entity_type, entity_id, &message)?;
            Ok(())
        })
        .await
    {
        tracing::warn!("the sync error was not recorded: {e}");
    }
}

// ---------------------------------------------------------------------------- the dispatch

pub async fn run(app: &App, integration: &Integration, sync_type: &str) -> SyncResult {
    let creds = match app
        .read({
            let id = integration.id;
            move |r| store::credentials(r, id)
        })
        .await
    {
        Ok(c) => c,
        Err(e) => return SyncResult::failed(e.message),
    };

    match integration.provider.as_str() {
        "quickbooks" => quickbooks(app, integration, creds.as_ref(), sync_type).await,
        "xero" => xero(app, integration, creds.as_ref(), sync_type).await,
        "sage" => sage(app, integration, creds.as_ref()).await,
        "datev" => crate::dexxter::datev_sync(app, integration).await,
        "dexxter" => crate::dexxter::dexxter_sync(app, integration).await,
        "gusto" => crate::payroll::sync_push(app, "gusto", integration, creds.as_ref()).await,
        "adp" => crate::payroll::sync_push(app, "adp", integration, creds.as_ref()).await,
        "slack" => slack_sync(app, integration, creds.as_ref()).await,
        "jira" => jira_sync(app, integration, creds.as_ref(), sync_type).await,
        "asana" => asana_sync(app, integration, creds.as_ref()).await,
        "trello" => trello_sync(app, integration, creds.as_ref()).await,
        "github" => github_sync(app, integration, creds.as_ref()).await,
        "github_connector" => crate::github::sync(app, integration).await,
        "gitlab" => gitlab_sync(app, integration, creds.as_ref()).await,
        "gmail" => crate::email::gmail_sync(app, integration, creds.as_ref()).await,
        "outlook_email" => crate::email::outlook_sync(app, integration, creds.as_ref()).await,
        "linear" => linear_sync(app, integration, creds.as_ref()).await,
        "microsoft_teams" => teams_sync(app, integration, creds.as_ref()).await,
        "activitywatch" => crate::activitywatch::sync(app, integration, sync_type).await,
        "slack_connector" => SyncResult::failed("Sync not implemented for this connector"),
        other => SyncResult::failed(format!("Sync is not available for {other}")),
    }
}

// ---------------------------------------------------------------------------- QuickBooks

async fn quickbooks(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
    sync_type: &str,
) -> SyncResult {
    let config = &integration.config;
    if !export_enabled(config, "quickbooks") {
        return SyncResult::ok("Export disabled by sync_direction", 0);
    }
    let realm = text(config, "realm_id");
    if realm.is_empty() {
        return SyncResult::failed("QuickBooks company not configured");
    }
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let base = providers::quickbooks_base(integration);
    let window = sync_window_start(config, 90, app.now());
    let mut synced = 0i64;
    let mut errors: Vec<String> = Vec::new();
    let customer_mappings = config_map(config, "customer_mappings");
    let mut new_mappings: Vec<(String, String)> = Vec::new();
    let item_mappings = config_map(config, "item_mappings");
    let mut new_item_mappings: Vec<(String, String)> = Vec::new();
    let account_mappings = config_map(config, "account_mappings");
    let default_account = text(config, "default_expense_account_id");

    if should_sync_invoices(config, sync_type) {
        let ids = match app.read(move |r| invoice_ids(r, window)).await {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("Error fetching invoices: {}", e.message));
                Vec::new()
            }
        };
        for id in ids {
            let invoice = match app.read(move |r| load_invoice(r, id)).await {
                Ok(Some(inv)) => inv,
                _ => continue,
            };
            let existing = match app
                .read({
                    let meta = invoice.meta.clone();
                    move |r| {
                        object_ref(
                            r,
                            "quickbooks",
                            "invoice",
                            id,
                            meta.as_deref(),
                            "invoice_id",
                        )
                    }
                })
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    errors.push(format!("Invoice {}: {}", invoice.id, e.message));
                    continue;
                }
            };
            let result: Result<Option<String>>;
            if let Some(existing_id) = existing {
                result = update_qb_invoice(app, &invoice, &existing_id, &token, &realm, base).await;
                if let Ok(ext) = &result {
                    let mut failed = None;
                    if let Some(ext) = ext {
                        let ext = ext.clone();
                        if let Err(e) = app
                            .write(move |tx| save_object_ref(tx, "quickbooks", "invoice", id, &ext))
                            .await
                        {
                            failed = Some(e.message);
                        }
                    }
                    if let Some(message) = failed {
                        errors.push(format!(
                            "Invoice {}: link not saved: {}",
                            invoice.id, message
                        ));
                    } else {
                        synced += 1;
                    }
                }
            } else {
                // Customer mapping
                let mut customer_id = customer_mappings
                    .get(&invoice.client_id.to_string())
                    .cloned();
                if customer_id.is_none() {
                    let query = format!(
                        "SELECT * FROM Customer WHERE DisplayName = '{}'",
                        invoice.client_name.replace('\'', "''")
                    );
                    let url = format!(
                        "{base}/v3/company/{realm}/query?query={}",
                        providers::url_encode(&query)
                    );
                    if let Ok(data) = providers::api_json(
                        app,
                        "GET",
                        &url,
                        &token,
                        None,
                        Some(("realmId", &realm)),
                    )
                    .await
                    {
                        let customers = data
                            .pointer("/QueryResponse/Customer")
                            .cloned()
                            .unwrap_or(Value::Null);
                        let id_found = match &customers {
                            Value::Array(list) => {
                                list.first().and_then(|c| providers::json_text(c, "Id"))
                            }
                            Value::Object(_) => providers::json_text(&customers, "Id"),
                            _ => None,
                        };
                        if let Some(found) = id_found {
                            customer_id = Some(found.clone());
                            new_mappings.push((invoice.client_id.to_string(), found));
                        }
                    }
                }
                let Some(customer_id) = customer_id else {
                    let msg = format!(
                        "Customer mapping not found for client {}. Cannot create QuickBooks invoice.",
                        invoice.client_id
                    );
                    errors.push(format!("Invoice {}: {msg}", invoice.id));
                    record_error(app, "quickbooks", "invoice", Some(invoice.id), &msg).await;
                    continue;
                };
                let mut lines = Vec::new();
                for item in &invoice.items {
                    let mut item_qb_id = item_mappings.get(&item.id.to_string()).cloned();
                    let item_name = if item.description.is_empty() {
                        "Service".to_owned()
                    } else {
                        item.description.clone()
                    };
                    if item_qb_id.is_none() {
                        let query = format!(
                            "SELECT * FROM Item WHERE Name = '{}'",
                            item_name.replace('\'', "''")
                        );
                        let url = format!(
                            "{base}/v3/company/{realm}/query?query={}",
                            providers::url_encode(&query)
                        );
                        if let Ok(data) = providers::api_json(
                            app,
                            "GET",
                            &url,
                            &token,
                            None,
                            Some(("realmId", &realm)),
                        )
                        .await
                        {
                            let items = data
                                .pointer("/QueryResponse/Item")
                                .cloned()
                                .unwrap_or(Value::Null);
                            let found = match &items {
                                Value::Array(list) => {
                                    list.first().and_then(|c| providers::json_text(c, "Id"))
                                }
                                Value::Object(_) => providers::json_text(&items, "Id"),
                                _ => None,
                            };
                            if let Some(found) = found {
                                item_qb_id = Some(found.clone());
                                new_item_mappings.push((item.id.to_string(), found));
                            }
                        }
                    }
                    let amount = match item.quantity.mul_round(item.unit_price, 4) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    let item_ref = match item_qb_id {
                        Some(id) => json!({"value": id, "name": item_name}),
                        None => json!({"name": item_name}),
                    };
                    lines.push(json!({
                        "Amount": amount,
                        "DetailType": "SalesItemLineDetail",
                        "SalesItemLineDetail": {
                            "Qty": item.quantity,
                            "UnitPrice": item.unit_price,
                            "ItemRef": item_ref,
                        }
                    }));
                }
                if lines.is_empty() {
                    errors.push(format!(
                        "Invoice {}: Invoice has no valid line items",
                        invoice.id
                    ));
                    continue;
                }
                let mut payload = json!({
                    "CustomerRef": {"value": customer_id},
                    "Line": lines,
                    "TxnDate": invoice.issue_date.to_string(),
                    "DueDate": invoice.due_date.to_string(),
                });
                if let Some(notes) = &invoice.notes
                    && let Some(obj) = payload.as_object_mut()
                {
                    obj.insert("CustomerMemo".to_owned(), json!({"value": notes}));
                }
                let url = format!("{base}/v3/company/{realm}/invoice");
                result = match providers::api_json(
                    app,
                    "POST",
                    &url,
                    &token,
                    Some(&payload),
                    Some(("realmId", &realm)),
                )
                .await
                {
                    Ok(data) => {
                        let ext = data
                            .pointer("/Invoice/Id")
                            .and_then(|v| providers::json_text(&json!({"v": v}), "v"));
                        if let Some(ext) = &ext {
                            let to_save = ext.clone();
                            match app
                                .write(move |tx| {
                                    save_object_ref(tx, "quickbooks", "invoice", id, &to_save)
                                })
                                .await
                            {
                                Ok(()) => Ok(Some(ext.clone())),
                                Err(e) => {
                                    Err(Error::internal(format!("link not saved: {}", e.message)))
                                }
                            }
                        } else {
                            Ok(ext)
                        }
                    }
                    Err(e) => Err(e),
                };
                match &result {
                    Ok(_) => synced += 1,
                    Err(e) => {
                        errors.push(format!("Invoice {}: {}", invoice.id, e.message));
                        record_error(app, "quickbooks", "invoice", Some(invoice.id), &e.message)
                            .await;
                    }
                }
            }
            if result.is_err() {
                continue;
            }
            if invoice.status == "paid" {
                let already = match app
                    .read({
                        let id = invoice.id;
                        move |r| {
                            let found: Option<String> = r
                                .query_row(
                                    "SELECT external_id FROM integration_object_links
                                     WHERE provider = 'quickbooks' AND entity_type = 'invoice_payment' AND entity_id = ?1",
                                    [id],
                                    |x| x.get(0),
                                )
                                .optional()?;
                            Ok(found)
                        }
                    })
                    .await
                    {
                        Ok(found) => found,
                        Err(e) => {
                            errors.push(format!("Invoice {}: {}", invoice.id, e.message));
                            continue;
                        }
                    };
                if already.is_none() {
                    let qb_invoice_id = match app
                        .read({
                            let id = invoice.id;
                            move |r| object_ref(r, "quickbooks", "invoice", id, None, "invoice_id")
                        })
                        .await
                    {
                        Ok(found) => found,
                        Err(e) => {
                            errors.push(format!("Invoice {}: {}", invoice.id, e.message));
                            continue;
                        }
                    };
                    if let (Some(qb_invoice_id), Some(customer_id)) = (
                        qb_invoice_id,
                        customer_mappings.get(&invoice.client_id.to_string()),
                    ) && !invoice.total_amount.is_zero()
                    {
                        let payload = json!({
                            "CustomerRef": {"value": customer_id},
                            "TotalAmt": invoice.total_amount,
                            "Line": [{
                                "Amount": invoice.total_amount,
                                "LinkedTxn": [{"TxnId": qb_invoice_id, "TxnType": "Invoice"}]
                            }]
                        });
                        let url = format!("{base}/v3/company/{realm}/payment");
                        match providers::api_json(
                            app,
                            "POST",
                            &url,
                            &token,
                            Some(&payload),
                            Some(("realmId", &realm)),
                        )
                        .await
                        {
                            Ok(data) => {
                                if let Some(ext) =
                                    data.pointer("/Payment/Id").and_then(Value::as_str)
                                {
                                    let ext = ext.to_owned();
                                    let id = invoice.id;
                                    if let Err(e) = app
                                        .write(move |tx| {
                                            save_object_ref(
                                                tx,
                                                "quickbooks",
                                                "invoice_payment",
                                                id,
                                                &ext,
                                            )
                                        })
                                        .await
                                    {
                                        errors.push(format!(
                                            "Invoice {} payment: link not saved: {}",
                                            invoice.id, e.message
                                        ));
                                    }
                                }
                            }
                            Err(e) => {
                                errors
                                    .push(format!("Invoice {} payment: {}", invoice.id, e.message));
                                record_error(
                                    app,
                                    "quickbooks",
                                    "invoice_payment",
                                    Some(invoice.id),
                                    &e.message,
                                )
                                .await;
                            }
                        }
                    }
                }
            }
        }
    }

    for (client, value) in new_mappings {
        let _ = save_mapping(
            app,
            integration,
            "customer_mappings",
            &client,
            Value::String(value),
        )
        .await;
    }
    for (item, value) in new_item_mappings {
        let _ = save_mapping(
            app,
            integration,
            "item_mappings",
            &item,
            Value::String(value),
        )
        .await;
    }

    if should_sync_expenses(config, sync_type) {
        let approved_only = flag(config, "sync_approved_expenses_only", true);
        let window_day = match app.read(|r| Ok(r.today()?.add_days(-90))).await {
            Ok(d) => d,
            Err(e) => return SyncResult::failed(e.message),
        };
        let ids = match app
            .read(move |r| expense_ids(r, window_day, approved_only))
            .await
        {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("Error fetching expenses: {}", e.message));
                Vec::new()
            }
        };
        for id in ids {
            let expense = match app.read(move |r| load_expense(r, id)).await {
                Ok(Some(e)) => e,
                _ => continue,
            };
            let existing = match app
                .read({
                    let meta = expense.meta.clone();
                    move |r| {
                        object_ref(
                            r,
                            "quickbooks",
                            "expense",
                            id,
                            meta.as_deref(),
                            "purchase_id",
                        )
                    }
                })
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    errors.push(format!("Expense {}: {}", expense.id, e.message));
                    record_error(app, "quickbooks", "expense", Some(expense.id), &e.message).await;
                    continue;
                }
            };
            if existing.is_some() {
                continue;
            }
            let mut account_id = default_account.clone();
            if let Some(category) = &expense.category
                && let Some(mapped) = account_mappings.get(category)
            {
                account_id = mapped.clone();
            }
            if account_id.is_empty() {
                let query = "SELECT * FROM Account WHERE AccountType = 'Expense' AND Active = true MAXRESULTS 1";
                let url = format!(
                    "{base}/v3/company/{realm}/query?query={}",
                    providers::url_encode(query)
                );
                if let Ok(data) =
                    providers::api_json(app, "GET", &url, &token, None, Some(("realmId", &realm)))
                        .await
                {
                    let accounts = data
                        .pointer("/QueryResponse/Account")
                        .cloned()
                        .unwrap_or(Value::Null);
                    let found = match &accounts {
                        Value::Array(list) => {
                            list.first().and_then(|c| providers::json_text(c, "Id"))
                        }
                        Value::Object(_) => providers::json_text(&accounts, "Id"),
                        _ => None,
                    };
                    if let Some(found) = found {
                        account_id = found.clone();
                        if let Some(category) = &expense.category {
                            let _ = save_mapping(
                                app,
                                integration,
                                "account_mappings",
                                category,
                                Value::String(found),
                            )
                            .await;
                        }
                    }
                }
            }
            if account_id.is_empty() {
                let msg = format!(
                    "No expense account found for expense {}. Configure account mapping or default_expense_account_id.",
                    expense.id
                );
                errors.push(format!("Expense {}: {msg}", expense.id));
                record_error(app, "quickbooks", "expense", Some(expense.id), &msg).await;
                continue;
            }
            let mut line = json!({
                "Amount": expense.amount,
                "DetailType": "AccountBasedExpenseLineDetail",
                "AccountBasedExpenseLineDetail": {"AccountRef": {"value": account_id}},
            });
            if let Some(desc) = &expense.description
                && let Some(obj) = line.as_object_mut()
            {
                obj.insert("Description".to_owned(), Value::String(desc.clone()));
            }
            let mut payload = json!({
                "PaymentType": "Cash",
                "AccountRef": {"value": account_id},
                "Line": [line],
                "TxnDate": expense.expense_date.to_string(),
            });
            if let Some(vendor) = &expense.vendor
                && let Some(obj) = payload.as_object_mut()
            {
                obj.insert("EntityRef".to_owned(), json!({"name": vendor}));
            }
            let url = format!("{base}/v3/company/{realm}/purchase");
            match providers::api_json(
                app,
                "POST",
                &url,
                &token,
                Some(&payload),
                Some(("realmId", &realm)),
            )
            .await
            {
                Ok(data) => {
                    let mut failed = None;
                    if let Some(ext) = data.pointer("/Purchase/Id").and_then(Value::as_str) {
                        let ext = ext.to_owned();
                        let id = expense.id;
                        if let Err(e) = app
                            .write(move |tx| save_object_ref(tx, "quickbooks", "expense", id, &ext))
                            .await
                        {
                            failed = Some(e.message);
                        }
                    }
                    if let Some(message) = failed {
                        errors.push(format!(
                            "Expense {}: link not saved: {}",
                            expense.id, message
                        ));
                    } else {
                        synced += 1;
                    }
                }
                Err(e) => {
                    errors.push(format!("Expense {}: {}", expense.id, e.message));
                    record_error(app, "quickbooks", "expense", Some(expense.id), &e.message).await;
                }
            }
        }
    }

    if should_sync_time_entries(config, sync_type) {
        let employee_mapping = config_map(config, "employee_mapping");
        let item_id = text(config, "default_service_item_id");
        let ids = match app.read(move |r| time_entry_ids(r, window)).await {
            Ok(ids) => ids,
            Err(e) => return SyncResult::failed(e.message),
        };
        for id in ids {
            let entry = match app.read(move |r| load_time(r, id)).await {
                Ok(Some(e)) => e,
                _ => continue,
            };
            let existing = match app
                .read(move |r| {
                    object_ref(r, "quickbooks", "time_entry", id, None, "time_activity_id")
                })
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    errors.push(format!("TimeEntry {}: {}", entry.id, e.message));
                    continue;
                }
            };
            if existing.is_some() {
                continue;
            }
            let Some(employee_ref) = employee_mapping.get(&entry.user_id.to_string()) else {
                continue;
            };
            let seconds = entry.duration_seconds.max(0);
            if seconds <= 0 {
                continue;
            }
            let total_minutes = (seconds + 30) / 60;
            let hours = total_minutes / 60;
            let minutes = total_minutes % 60;
            let mut payload = json!({
                "NameOf": "Employee",
                "EmployeeRef": {"value": employee_ref},
                "TxnDate": entry.work_date.to_string(),
                "Hours": hours,
                "Minutes": minutes,
                "Description": entry.notes.clone().unwrap_or_else(|| format!("Time Will Bill entry {}", entry.id)),
            });
            if !item_id.is_empty()
                && let Some(obj) = payload.as_object_mut()
            {
                obj.insert("ItemRef".to_owned(), json!({"value": item_id}));
            }
            let url = format!("{base}/v3/company/{realm}/timeactivity");
            match providers::api_json(
                app,
                "POST",
                &url,
                &token,
                Some(&payload),
                Some(("realmId", &realm)),
            )
            .await
            {
                Ok(data) => {
                    let mut failed = None;
                    if let Some(ext) = data.pointer("/TimeActivity/Id").and_then(Value::as_str) {
                        let ext = ext.to_owned();
                        if let Err(e) = app
                            .write(move |tx| {
                                save_object_ref(tx, "quickbooks", "time_entry", entry.id, &ext)
                            })
                            .await
                        {
                            failed = Some(e.message);
                        }
                    }
                    if let Some(message) = failed {
                        errors.push(format!(
                            "TimeEntry {}: link not saved: {}",
                            entry.id, message
                        ));
                    } else {
                        synced += 1;
                    }
                }
                Err(e) => {
                    errors.push(format!("TimeEntry {}: {}", entry.id, e.message));
                    record_error(app, "quickbooks", "time_entry", Some(entry.id), &e.message).await;
                }
            }
        }
    }

    let message = if errors.is_empty() {
        format!("Successfully synced {synced} items.")
    } else {
        format!(
            "Sync completed with {} error(s). Synced {synced} items.",
            errors.len()
        )
    };
    SyncResult {
        success: true,
        message,
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

async fn update_qb_invoice(
    app: &App,
    invoice: &InvoiceRow,
    qb_invoice_id: &str,
    token: &str,
    realm: &str,
    base: &str,
) -> Result<Option<String>> {
    let query = format!(
        "SELECT * FROM Invoice WHERE Id = '{}'",
        qb_invoice_id.replace('\'', "")
    );
    let url = format!(
        "{base}/v3/company/{realm}/query?query={}",
        providers::url_encode(&query)
    );
    let existing =
        providers::api_json(app, "GET", &url, token, None, Some(("realmId", realm))).await?;
    let qb_inv = match existing.pointer("/QueryResponse/Invoice") {
        Some(Value::Array(list)) => list.first().cloned(),
        Some(v @ Value::Object(_)) => Some(v.clone()),
        _ => None,
    };
    let Some(qb_inv) = qb_inv else {
        // Recreate
        return Err(Error::conflict("Existing QuickBooks invoice not found"));
    };
    let mut payload = json!({
        "Id": qb_inv.get("Id").cloned().unwrap_or(Value::Null),
        "SyncToken": qb_inv.get("SyncToken").cloned().unwrap_or(Value::Null),
        "sparse": true,
        "DueDate": invoice.due_date.to_string(),
    });
    if let Some(notes) = &invoice.notes
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "CustomerMemo".to_owned(),
            json!({"value": notes.chars().take(1000).collect::<String>()}),
        );
    }
    let url = format!("{base}/v3/company/{realm}/invoice");
    let data = providers::api_json(
        app,
        "POST",
        &url,
        token,
        Some(&payload),
        Some(("realmId", realm)),
    )
    .await?;
    Ok(data
        .pointer("/Invoice/Id")
        .and_then(Value::as_str)
        .map(str::to_owned))
}

// ---------------------------------------------------------------------------- Xero

async fn xero(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
    sync_type: &str,
) -> SyncResult {
    let config = &integration.config;
    if !export_enabled(config, "xero") {
        return SyncResult::ok("Export disabled by sync_direction", 0);
    }
    let tenant = {
        let t = text(config, "tenant_id");
        if t.is_empty() {
            creds
                .and_then(|c| c.extra_data.get("tenantId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        } else {
            t
        }
    };
    if tenant.is_empty() {
        return SyncResult::failed("Xero tenant not configured");
    }
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let window = sync_window_start(config, 90, app.now());
    let mut synced = 0i64;
    let mut errors: Vec<String> = Vec::new();
    let contact_mappings = config_map(config, "contact_mappings");
    let item_mappings = config_map(config, "item_mappings");
    let account_mappings = config_map(config, "account_mappings");
    let default_account = {
        let v = text(config, "default_expense_account_code");
        if v.is_empty() { "200".to_owned() } else { v }
    };

    if should_sync_invoices(config, sync_type) {
        let ids = match app.read(move |r| invoice_ids(r, window)).await {
            Ok(ids) => ids,
            Err(e) => return SyncResult::failed(e.message),
        };
        for id in ids {
            let invoice = match app.read(move |r| load_invoice(r, id)).await {
                Ok(Some(inv)) => inv,
                _ => continue,
            };
            let existing = match app
                .read({
                    let meta = invoice.meta.clone();
                    move |r| object_ref(r, "xero", "invoice", id, meta.as_deref(), "invoice_id")
                })
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    errors.push(format!(
                        "Error syncing invoice {}: {}",
                        invoice.id, e.message
                    ));
                    continue;
                }
            };
            if existing
                .as_deref()
                .is_some_and(|value| !is_pending_ref(value))
            {
                continue;
            }
            let contact = match contact_mappings.get(&invoice.client_id.to_string()) {
                Some(id) => json!({"ContactID": id}),
                None => json!({"Name": invoice.client_name}),
            };
            let mut lines = Vec::new();
            for item in &invoice.items {
                let mut line = json!({
                    "Description": item.description,
                    "Quantity": item.quantity,
                    "UnitAmount": item.unit_price,
                    "LineAmount": item.quantity.mul_round(item.unit_price, 4).unwrap_or(Dec4::ZERO),
                });
                if let Some(code) = item_mappings.get(&item.id.to_string())
                    && let Some(obj) = line.as_object_mut()
                {
                    obj.insert("ItemCode".to_owned(), Value::String(code.clone()));
                }
                lines.push(line);
            }
            let payload = json!({"Invoices": [{
                "Type": "ACCREC",
                "Date": invoice.issue_date.to_string(),
                "DueDate": invoice.due_date.to_string(),
                "Contact": contact,
                "LineItems": lines,
            }]});
            let proceed = match app
                .write(move |tx| begin_external(tx, "xero", "invoice", id))
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    errors.push(format!("Invoice {}: {}", invoice.id, e.message));
                    continue;
                }
            };
            if !proceed {
                continue;
            }
            let idem = xero_idempotency_key(integration.id, "invoice", id);
            match providers::api_json_with_headers(
                app,
                "POST",
                "https://api.xero.com/api.xro/2.0/Invoices",
                &token,
                Some(&payload),
                Some(("Xero-tenant-id", &tenant)),
                &[("Idempotency-Key", idem.as_str())],
            )
            .await
            {
                Ok(data) => {
                    if let Some(ext) = data
                        .pointer("/Invoices/0/InvoiceID")
                        .and_then(Value::as_str)
                    {
                        let ext = ext.to_owned();
                        match app
                            .write(move |tx| save_object_ref(tx, "xero", "invoice", id, &ext))
                            .await
                        {
                            Ok(()) => synced += 1,
                            Err(e) => errors.push(format!(
                                "Invoice {}: saved in Xero but the link could not be saved: {}",
                                invoice.id, e.message
                            )),
                        }
                    } else {
                        errors.push(format!(
                            "Invoice {}: Xero reply has no invoice id",
                            invoice.id
                        ));
                    }
                }
                Err(e) => {
                    errors.push(format!(
                        "Error syncing invoice {}: {}",
                        invoice.id, e.message
                    ));
                }
            }
        }
    }

    if should_sync_expenses(config, sync_type) {
        let approved_only = flag(config, "sync_approved_expenses_only", true);
        let since = match app.read(|r| Ok(r.today()?.add_days(-90))).await {
            Ok(d) => d,
            Err(e) => return SyncResult::failed(e.message),
        };
        let ids = match app
            .read(move |r| expense_ids(r, since, approved_only))
            .await
        {
            Ok(ids) => ids,
            Err(e) => return SyncResult::failed(e.message),
        };
        let mut xero_user: Option<String> = None;
        for id in ids {
            let expense = match app.read(move |r| load_expense(r, id)).await {
                Ok(Some(e)) => e,
                _ => continue,
            };
            let existing = match app
                .read({
                    let meta = expense.meta.clone();
                    move |r| object_ref(r, "xero", "expense", id, meta.as_deref(), "expense_id")
                })
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    errors.push(format!(
                        "Error syncing expense {}: {}",
                        expense.id, e.message
                    ));
                    continue;
                }
            };
            if existing
                .as_deref()
                .is_some_and(|value| !is_pending_ref(value))
            {
                synced += 1;
                continue;
            }
            if xero_user.is_none() {
                let configured = text(config, "xero_user_id");
                xero_user = Some(if configured.is_empty() {
                    match providers::api_json(
                        app,
                        "GET",
                        "https://api.xero.com/api.xro/2.0/Users",
                        &token,
                        None,
                        Some(("Xero-tenant-id", &tenant)),
                    )
                    .await
                    {
                        Ok(data) => data
                            .pointer("/Users/0/UserID")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        Err(e) => {
                            errors.push(format!("Xero user for expense claims: {}", e.message));
                            String::new()
                        }
                    }
                } else {
                    configured
                });
            }
            let Some(user_id) = xero_user.as_deref().filter(|s| !s.is_empty()) else {
                errors.push("Xero user for expense claims was not found".to_owned());
                break;
            };
            let mut account_code = default_account.clone();
            if let Some(category) = &expense.category
                && let Some(mapped) = account_mappings.get(category)
            {
                account_code = mapped.clone();
            }
            let proceed = match app
                .write(move |tx| begin_external(tx, "xero", "expense", id))
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    errors.push(format!("Expense {}: {}", expense.id, e.message));
                    continue;
                }
            };
            if !proceed {
                synced += 1;
                continue;
            }
            // Xero makes an expense claim from a DRAFT receipt and the user's claim.
            let receipt_payload = json!({"Receipts": [{
                "Date": expense.expense_date.to_string(),
                "Contact": {"Name": expense.vendor.clone().unwrap_or_else(|| "Unknown".to_owned())},
                "LineItems": [{
                    "Description": expense.description.clone().unwrap_or_else(|| "Expense".to_owned()),
                    "Quantity": 1,
                    "UnitAmount": expense.amount,
                    "LineAmount": expense.amount,
                    "AccountCode": account_code,
                }],
                "User": {"UserID": user_id},
            }]});
            let receipt_idem = xero_idempotency_key(integration.id, "receipt", id);
            let receipt_id = match providers::api_json_with_headers(
                app,
                "PUT",
                "https://api.xero.com/api.xro/2.0/Receipts",
                &token,
                Some(&receipt_payload),
                Some(("Xero-tenant-id", &tenant)),
                &[("Idempotency-Key", receipt_idem.as_str())],
            )
            .await
            {
                Ok(data) => data
                    .pointer("/Receipts/0/ReceiptID")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                Err(e) => {
                    errors.push(format!(
                        "Error syncing expense {}: {}",
                        expense.id, e.message
                    ));
                    record_error(app, "xero", "expense", Some(expense.id), &e.message).await;
                    continue;
                }
            };
            let Some(receipt_id) = receipt_id else {
                errors.push(format!("Xero receipt for expense {} has no id", expense.id));
                continue;
            };
            let claim_payload = json!({"ExpenseClaims": [{
                "Status": "SUBMITTED",
                "User": {"UserID": user_id},
                "Receipts": [{"ReceiptID": receipt_id}],
            }]});
            let claim_idem = xero_idempotency_key(integration.id, "expense_claim", id);
            match providers::api_json_with_headers(
                app,
                "PUT",
                "https://api.xero.com/api.xro/2.0/ExpenseClaims",
                &token,
                Some(&claim_payload),
                Some(("Xero-tenant-id", &tenant)),
                &[("Idempotency-Key", claim_idem.as_str())],
            )
            .await
            {
                Ok(data) => {
                    if let Some(ext) = data
                        .pointer("/ExpenseClaims/0/ExpenseClaimID")
                        .and_then(Value::as_str)
                    {
                        let ext = ext.to_owned();
                        match app
                            .write(move |tx| save_object_ref(tx, "xero", "expense", id, &ext))
                            .await
                        {
                            Ok(()) => synced += 1,
                            Err(e) => errors.push(format!(
                                "Expense {}: saved in Xero but the link could not be saved: {}",
                                expense.id, e.message
                            )),
                        }
                    } else {
                        errors.push(format!(
                            "Expense {}: Xero claim reply has no id",
                            expense.id
                        ));
                    }
                }
                Err(e) => {
                    errors.push(format!(
                        "Error syncing expense {}: {}",
                        expense.id, e.message
                    ));
                    record_error(app, "xero", "expense", Some(expense.id), &e.message).await;
                }
            }
        }
    }

    if should_sync_time_entries(config, sync_type) {
        let project_mapping = config_map(config, "project_mapping");
        let employee_mapping = config_map(config, "employee_mapping");
        let ids = match app.read(move |r| time_entry_ids(r, window)).await {
            Ok(ids) => ids,
            Err(e) => return SyncResult::failed(e.message),
        };
        for id in ids {
            let entry = match app.read(move |r| load_time(r, id)).await {
                Ok(Some(e)) => e,
                _ => continue,
            };
            let existing = match app
                .read(move |r| object_ref(r, "xero", "time_entry", id, None, "time_id"))
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    errors.push(format!("TimeEntry {}: {}", entry.id, e.message));
                    continue;
                }
            };
            if existing
                .as_deref()
                .is_some_and(|value| !is_pending_ref(value))
            {
                continue;
            }
            let Some(project_id) = entry.project_id else {
                continue;
            };
            let Some(xero_project) = project_mapping.get(&project_id.to_string()) else {
                continue;
            };
            let minutes = (entry.duration_seconds + 30) / 60;
            if minutes <= 0 {
                continue;
            }
            let payload = json!({
                "userId": employee_mapping.get(&entry.user_id.to_string()).cloned().unwrap_or_default(),
                "dateUtc": format!("{}Z", entry.start_time.to_string().trim_end_matches('Z')),
                "duration": minutes,
                "description": entry.notes.clone().unwrap_or_else(|| format!("Time Will Bill #{}", entry.id)),
            });
            let url = format!("https://api.xero.com/projects.xro/2.0/Projects/{xero_project}/Time");
            let proceed = match app
                .write(move |tx| begin_external(tx, "xero", "time_entry", id))
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    errors.push(format!("TimeEntry {}: {}", entry.id, e.message));
                    continue;
                }
            };
            if !proceed {
                continue;
            }
            let idem = xero_idempotency_key(integration.id, "time_entry", id);
            match providers::api_json_with_headers(
                app,
                "POST",
                &url,
                &token,
                Some(&payload),
                Some(("Xero-tenant-id", &tenant)),
                &[("Idempotency-Key", idem.as_str())],
            )
            .await
            {
                Ok(data) => {
                    let ext = data
                        .get("timeEntryId")
                        .or_else(|| data.get("TimeEntryID"))
                        .or_else(|| data.get("timeId"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let Some(ext) = ext {
                        match app
                            .write(move |tx| {
                                save_object_ref(tx, "xero", "time_entry", entry.id, &ext)
                            })
                            .await
                        {
                            Ok(()) => synced += 1,
                            Err(e) => errors.push(format!(
                                "TimeEntry {}: saved in Xero but the link could not be saved: {}",
                                entry.id, e.message
                            )),
                        }
                    } else {
                        errors.push(format!(
                            "TimeEntry {}: Xero reply has no time entry id",
                            entry.id
                        ));
                    }
                }
                Err(e) => {
                    errors.push(format!("TimeEntry {}: {}", entry.id, e.message));
                    record_error(app, "xero", "time_entry", Some(entry.id), &e.message).await;
                }
            }
        }
    }

    SyncResult {
        success: true,
        message: format!("Successfully synced {synced} items."),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- Sage

fn sage_items(data: &Value) -> Vec<Value> {
    if let Some(list) = data.as_array() {
        return list.clone();
    }
    data.get("$items")
        .or_else(|| data.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

async fn sage(app: &App, integration: &Integration, creds: Option<&Credentials>) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    // The documented sales invoice needs a sales ledger account on every line.
    let mut sales_ledger = text(&integration.config, "sales_ledger_account_id");
    if sales_ledger.is_empty() {
        let url = "https://api.accounting.sage.com/v3.1/ledger_accounts?visible_in=sales&items_per_page=25";
        match providers::api_json(app, "GET", url, &token, None, None).await {
            Ok(data) => {
                sales_ledger = sage_items(&data)
                    .first()
                    .and_then(|v| providers::json_text(v, "id"))
                    .unwrap_or_default();
            }
            Err(e) => return SyncResult::failed(format!("Sales ledger account: {}", e.message)),
        }
    }
    if sales_ledger.is_empty() {
        return SyncResult::failed("No sales ledger account found in Sage");
    }
    let mut contact_mappings = config_map(&integration.config, "contact_mappings");
    let ids = match app.read(|r| invoice_ids(r, Instant::from_unix(0))).await {
        Ok(ids) => ids,
        Err(e) => return SyncResult::failed(e.message),
    };
    let mut synced = 0i64;
    let mut errors: Vec<String> = Vec::new();
    for id in ids.into_iter().take(50) {
        let invoice = match app.read(move |r| load_invoice(r, id)).await {
            Ok(Some(inv)) => inv,
            _ => continue,
        };
        let existing = match app
            .read({
                let meta = invoice.meta.clone();
                move |r| object_ref(r, "sage", "invoice", id, meta.as_deref(), "invoice_id")
            })
            .await
        {
            Ok(found) => found,
            Err(e) => {
                errors.push(format!("{}: {}", invoice.invoice_number, e.message));
                continue;
            }
        };
        if existing.is_some() {
            continue;
        }
        let client_key = invoice.client_id.to_string();
        let mut contact_id = contact_mappings.get(&client_key).cloned();
        if contact_id.is_none() {
            let search_url = format!(
                "https://api.accounting.sage.com/v3.1/contacts?search={}&contact_type_id=CUSTOMER&items_per_page=25",
                providers::url_encode(&invoice.client_name)
            );
            if let Ok(data) = providers::api_json(app, "GET", &search_url, &token, None, None).await
            {
                let wanted = invoice.client_name.trim().to_ascii_lowercase();
                for item in sage_items(&data) {
                    let name = item
                        .get("displayed_as")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if name == wanted
                        && let Some(found) = providers::json_text(&item, "id")
                    {
                        contact_id = Some(found);
                        break;
                    }
                }
            }
        }
        if contact_id.is_none() {
            let payload = json!({"contact": {
                "name": invoice.client_name,
                "contact_type_ids": ["CUSTOMER"],
            }});
            match providers::api_json(
                app,
                "POST",
                "https://api.accounting.sage.com/v3.1/contacts",
                &token,
                Some(&payload),
                None,
            )
            .await
            {
                Ok(data) => {
                    contact_id = data
                        .get("id")
                        .or_else(|| data.pointer("/contact/id"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                Err(e) => {
                    errors.push(format!(
                        "Contact for {}: {}",
                        invoice.client_name, e.message
                    ));
                    continue;
                }
            }
        }
        let Some(contact_id) = contact_id else {
            errors.push(format!(
                "Contact for {} was not found or made",
                invoice.client_name
            ));
            continue;
        };
        if !contact_mappings.contains_key(&client_key) {
            contact_mappings.insert(client_key.clone(), contact_id.clone());
            let _ = save_mapping(
                app,
                integration,
                "contact_mappings",
                &client_key,
                Value::String(contact_id.clone()),
            )
            .await;
        }
        let lines: Vec<Value> = if invoice.items.is_empty() {
            vec![json!({
                "description": "Invoice total",
                "ledger_account_id": sales_ledger,
                "unit_price": invoice.total_amount,
                "quantity": 1,
            })]
        } else {
            invoice
                .items
                .iter()
                .map(|i| {
                    json!({
                        "description": if i.description.is_empty() { "Service" } else { &i.description },
                        "ledger_account_id": sales_ledger,
                        "unit_price": i.unit_price,
                        "quantity": i.quantity,
                    })
                })
                .collect()
        };
        let payload = json!({"sales_invoice": {
            "contact_id": contact_id,
            "date": invoice.issue_date.to_string(),
            "due_date": invoice.due_date.to_string(),
            "reference": invoice.invoice_number,
            "notes": invoice.notes.clone().unwrap_or_default(),
            "invoice_lines": lines,
        }});
        match providers::api_json(
            app,
            "POST",
            "https://api.accounting.sage.com/v3.1/sales_invoices",
            &token,
            Some(&payload),
            None,
        )
        .await
        {
            Ok(data) => {
                let mut failed = None;
                if let Some(ext) = data
                    .get("id")
                    .or_else(|| data.pointer("/sales_invoice/id"))
                    .and_then(Value::as_str)
                {
                    let ext = ext.to_owned();
                    if let Err(e) = app
                        .write(move |tx| save_object_ref(tx, "sage", "invoice", id, &ext))
                        .await
                    {
                        failed = Some(e.message);
                    }
                }
                if let Some(message) = failed {
                    errors.push(format!(
                        "{}: link not saved: {}",
                        invoice.invoice_number, message
                    ));
                } else {
                    synced += 1;
                }
            }
            Err(e) => errors.push(format!("{}: {}", invoice.invoice_number, e.message)),
        }
    }
    SyncResult {
        success: errors.is_empty(),
        message: format!("Synced {synced} invoices"),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- Slack (OAuth connector)

async fn slack_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let mut synced = 0i64;
    let mut errors = Vec::new();
    let mut config = integration.config.clone();
    let channels_req = http::Request::get(
        "https://slack.com/api/conversations.list?types=public_channel,private_channel&exclude_archived=true",
    )
    .header("authorization", format!("Bearer {token}"));
    match providers::send(app, channels_req).await {
        Ok(reply) if reply.status == 200 => {
            let data: Value = reply.json().unwrap_or(Value::Null);
            if data.get("ok").and_then(Value::as_bool) == Some(true) {
                let channels = data
                    .get("channels")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                synced += channels.len() as i64;
                let list: Vec<Value> = channels
                    .iter()
                    .map(|ch| {
                        json!({
                            "id": ch.get("id"),
                            "name": ch.get("name"),
                            "is_private": ch.get("is_private").and_then(Value::as_bool).unwrap_or(false),
                        })
                    })
                    .collect();
                if let Some(obj) = config.as_object_mut() {
                    obj.insert("channels".to_owned(), Value::Array(list));
                }
            } else {
                errors.push(format!(
                    "Slack API error: {}",
                    providers::json_text(&data, "error")
                        .unwrap_or_else(|| "Unknown error".to_owned())
                ));
            }
        }
        Ok(_) => errors.push("Slack conversations.list failed".to_owned()),
        Err(e) => errors.push(e.message),
    }
    let users_req = http::Request::get("https://slack.com/api/users.list")
        .header("authorization", format!("Bearer {token}"));
    match providers::send(app, users_req).await {
        Ok(reply) if reply.status == 200 => {
            let data: Value = reply.json().unwrap_or(Value::Null);
            if data.get("ok").and_then(Value::as_bool) == Some(true) {
                let members = data
                    .get("members")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                synced += members.len() as i64;
                let list: Vec<Value> = members
                    .iter()
                    .filter(|u| u.get("deleted").and_then(Value::as_bool) != Some(true))
                    .map(|u| {
                        json!({
                            "id": u.get("id"),
                            "name": u.get("name"),
                            "real_name": u.get("real_name").and_then(Value::as_str).unwrap_or(""),
                            "email": u.pointer("/profile/email").and_then(Value::as_str).unwrap_or(""),
                        })
                    })
                    .collect();
                if let Some(obj) = config.as_object_mut() {
                    obj.insert("users".to_owned(), Value::Array(list));
                }
            } else {
                errors.push(format!(
                    "Slack API error: {}",
                    providers::json_text(&data, "error")
                        .unwrap_or_else(|| "Unknown error".to_owned())
                ));
            }
        }
        Ok(_) => errors.push("Slack users.list failed".to_owned()),
        Err(e) => errors.push(e.message),
    }
    let id = integration.id;
    if let Err(e) = app
        .write(move |tx| store::save_config(tx, id, &config))
        .await
    {
        errors.push(format!("Slack settings not saved: {}", e.message));
    }
    SyncResult {
        success: true,
        message: format!("Sync completed. Found {synced} items."),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- Jira

fn jira_description(issue_fields: &Value) -> Option<String> {
    let desc = issue_fields.get("description")?;
    if let Some(text) = desc.as_str() {
        return Some(text.to_owned());
    }
    desc.pointer("/content/0/content/0/text")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn map_jira_status(config: &Value, status: &str) -> String {
    if let Some(map) = config.get("status_mapping").and_then(Value::as_object)
        && let Some(found) = map.get(status).and_then(Value::as_str)
    {
        return found.to_owned();
    }
    match status {
        "To Do" => "todo",
        "In Progress" => "in_progress",
        "Done" | "Closed" => "done",
        _ => "todo",
    }
    .to_owned()
}

async fn upsert_jira_issue(
    app: &App,
    integration: &Integration,
    actor: &User,
    client_id: i64,
    issue: &Value,
) -> Result<()> {
    let key = issue
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::invalid("No issue key"))?
        .to_owned();
    let fields = issue.get("fields").cloned().unwrap_or_else(|| json!({}));
    let project_key = fields
        .pointer("/project/key")
        .and_then(Value::as_str)
        .unwrap_or("Jira")
        .to_owned();
    let summary = fields
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let status_name = fields
        .pointer("/status/name")
        .and_then(Value::as_str)
        .unwrap_or("To Do");
    let mapped_status = map_jira_status(&integration.config, status_name);
    let description_text = jira_description(&fields);
    let desc = match description_text {
        Some(extra) if !summary.is_empty() => format!("{summary}\n\n{extra}"),
        Some(extra) => extra,
        None => summary.clone(),
    };
    let issue_id = issue.get("id").cloned().unwrap_or(Value::Null);
    let key_clone = key.clone();
    let project_key_clone = project_key.clone();
    let config_status = mapped_status.clone();
    let actor = actor.clone();
    app.write(move |tx| {
        let project = ensure_project(
            tx,
            &actor,
            client_id,
            "jira",
            &project_key_clone,
            &project_key_clone,
            Some(&format!("Synced from Jira project {project_key_clone}")),
        )?;
        ensure_task(
            tx,
            &actor,
            project,
            "jira",
            &key_clone,
            &key_clone,
            if desc.is_empty() { None } else { Some(&desc) },
            &config_status,
            json!({"jira_issue_id": issue_id}),
        )?;
        Ok(())
    })
    .await?;
    Ok(())
}

/// Adds `AND updated >= -7d` to a JQL query before its ORDER BY part.
fn jira_incremental_jql(jql: &str) -> String {
    let text = jql.trim();
    // Find the last top-level ORDER BY, skipping quoted texts.
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut quote: Option<u8> = None;
    let mut order_at: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"order by")
            && (i == 0 || bytes[i - 1].is_ascii_whitespace())
            && bytes.get(i + 8).is_none_or(|c| c.is_ascii_whitespace())
        {
            order_at = Some(i);
        }
        i += 1;
    }
    match order_at {
        Some(at) => format!(
            "{} AND updated >= -7d {}",
            text[..at].trim_end(),
            text[at..].trim_start()
        ),
        None => format!("{text} AND updated >= -7d"),
    }
}

async fn jira_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
    sync_type: &str,
) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let (actor, client_id) = match sync_context(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let base = {
        let raw = text(&integration.config, "jira_url");
        if raw.is_empty() {
            "https://your-domain.atlassian.net".to_owned()
        } else {
            raw.trim_end_matches('/').to_owned()
        }
    };
    let mut jql = {
        let raw = text(&integration.config, "jql");
        if raw.is_empty() {
            "assignee = currentUser() AND status != Done ORDER BY updated DESC".to_owned()
        } else {
            raw
        }
    };
    if sync_type == "incremental" {
        jql = jira_incremental_jql(&jql);
    }
    let url = format!(
        "{base}/rest/api/3/search?jql={}&maxResults=100&fields=summary,description,status,assignee,project,created,updated",
        providers::url_encode(&jql)
    );
    let req = http::Request::get(url)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json");
    let data = match providers::send(app, req).await {
        Ok(reply) if reply.status == 200 => reply.json::<Value>().unwrap_or(Value::Null),
        Ok(reply) => {
            return SyncResult::failed(format!("Jira API returned status {}", reply.status));
        }
        Err(e) => return SyncResult::failed(format!("Sync failed: {}", e.message)),
    };
    let issues = data
        .get("issues")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut synced = 0i64;
    let mut errors = Vec::new();
    for issue in &issues {
        match upsert_jira_issue(app, integration, &actor, client_id, issue).await {
            Ok(()) => synced += 1,
            Err(e) => errors.push(format!(
                "Error syncing issue {}: {}",
                issue
                    .get("key")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown"),
                e.message
            )),
        }
    }
    SyncResult {
        success: true,
        message: format!("Sync completed. Synced {synced} issues."),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

pub async fn jira_sync_issue(app: &App, integration: &Integration, issue_key: &str) -> Result<()> {
    let creds = app
        .read({
            let id = integration.id;
            move |r| store::credentials(r, id)
        })
        .await?;
    let token = providers::access_token(app, integration, creds.as_ref()).await?;
    let (actor, client_id) = sync_context(app, integration).await?;
    let base = {
        let raw = text(&integration.config, "jira_url");
        if raw.is_empty() {
            "https://your-domain.atlassian.net".to_owned()
        } else {
            raw.trim_end_matches('/').to_owned()
        }
    };
    let url = format!("{base}/rest/api/3/issue/{issue_key}");
    let req = http::Request::get(url)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json");
    let reply = providers::send(app, req).await?;
    if !reply.ok() {
        return Err(Error::invalid(format!(
            "Jira API returned status {}",
            reply.status
        )));
    }
    let issue: Value = reply.json()?;
    upsert_jira_issue(app, integration, &actor, client_id, &issue).await
}

// ---------------------------------------------------------------------------- Asana

async fn asana_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let (actor, client_id) = match sync_context(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let workspace = text(&integration.config, "workspace_gid");
    if workspace.is_empty() {
        return SyncResult::failed("Workspace GID not configured");
    }
    let url = format!(
        "https://app.asana.com/api/1.0/projects?workspace={}&opt_fields=name,notes,archived",
        providers::url_encode(&workspace)
    );
    let req = http::Request::get(url)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json");
    let data = match providers::send(app, req).await {
        Ok(reply) if reply.ok() => reply.json::<Value>().unwrap_or(Value::Null),
        Ok(reply) => {
            return SyncResult::failed(format!("Connection test failed: {}", reply.status));
        }
        Err(e) => return SyncResult::failed(e.message),
    };
    let projects = data
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut synced = 0i64;
    let mut errors = Vec::new();
    for project in projects {
        let gid = providers::json_text(&project, "gid").unwrap_or_default();
        let name = project
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Asana project")
            .trim()
            .chars()
            .take(200)
            .collect::<String>();
        if gid.is_empty() {
            continue;
        }
        let archived = project
            .get("archived")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let notes = project
            .get("notes")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let gid_c = gid.clone();
        let actor_c = actor.clone();
        let project_id = match app
            .write(move |tx| {
                let id = ensure_project(
                    tx,
                    &actor_c,
                    client_id,
                    "asana",
                    &gid_c,
                    &name,
                    notes.as_deref(),
                )?;
                Ok(id)
            })
            .await
        {
            Ok(id) => id,
            Err(e) => {
                errors.push(format!("Error syncing project: {}", e.message));
                continue;
            }
        };
        let _ = archived;
        let tasks_url = format!(
            "https://app.asana.com/api/1.0/projects/{gid}/tasks?opt_fields=name,notes,completed,due_on"
        );
        let req = http::Request::get(tasks_url)
            .header("authorization", format!("Bearer {token}"))
            .header("accept", "application/json");
        let Ok(reply) = providers::send(app, req).await else {
            continue;
        };
        if !reply.ok() {
            continue;
        }
        let data: Value = reply.json().unwrap_or(Value::Null);
        for task in data
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let tgid = providers::json_text(&task, "gid").unwrap_or_default();
            if tgid.is_empty() {
                continue;
            }
            let detail_url = format!(
                "https://app.asana.com/api/1.0/tasks/{tgid}?opt_fields=name,notes,completed,due_on,assignee"
            );
            let req = http::Request::get(detail_url)
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json");
            let Ok(detail_reply) = providers::send(app, req).await else {
                continue;
            };
            if !detail_reply.ok() {
                continue;
            }
            let detail: Value = detail_reply.json().unwrap_or(Value::Null);
            let task_data = detail.get("data").cloned().unwrap_or_else(|| json!({}));
            let tname = task_data
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Task")
                .trim()
                .to_owned();
            let tstatus = if task_data
                .get("completed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "done"
            } else {
                "todo"
            };
            let notes = task_data
                .get("notes")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let tgid_c = tgid.clone();
            let actor = actor.clone();
            match app
                .write(move |tx| {
                    ensure_task(
                        tx,
                        &actor,
                        project_id,
                        "asana",
                        &tgid_c,
                        &tname,
                        notes.as_deref(),
                        tstatus,
                        json!({"asana_task_gid": tgid_c}),
                    )?;
                    Ok(())
                })
                .await
            {
                Ok(()) => synced += 1,
                Err(e) => errors.push(format!("Error syncing task: {}", e.message)),
            }
        }
    }
    SyncResult {
        success: true,
        message: format!("Synced {synced} items"),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- Trello

async fn trello_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let (api_key, _) = match app.read(|r| store::settings_credentials(r, "trello")).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let token = creds
        .and_then(|c| c.access_token.clone())
        .unwrap_or_default();
    if token.is_empty() || api_key.is_empty() {
        return SyncResult::failed("Trello credentials not configured");
    }
    let (actor, client_id) = match sync_context(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let direction = {
        let d = text(&integration.config, "sync_direction");
        if d.is_empty() {
            "trello_to_timetracker".to_owned()
        } else {
            d
        }
    };
    if direction == "timetracker_to_trello" {
        return trello_push(app, integration, &actor, client_id, &api_key, &token).await;
    }
    let boards_url = format!(
        "https://api.trello.com/1/members/me/boards?key={}&token={}&filter=open",
        providers::url_encode(&api_key),
        providers::url_encode(&token)
    );
    let req = http::Request::get(boards_url);
    let boards = match providers::send(app, req).await {
        Ok(reply) if reply.ok() => reply.json::<Vec<Value>>().unwrap_or_default(),
        Ok(reply) => return SyncResult::failed(format!("Trello boards failed: {}", reply.status)),
        Err(e) => return SyncResult::failed(e.message),
    };
    let board_filter = string_list(&integration.config, "board_ids");
    let mut boards: Vec<Value> = boards;
    if !board_filter.is_empty() {
        boards.retain(|b| {
            providers::json_text(b, "id")
                .map(|id| board_filter.contains(&id))
                .unwrap_or(false)
        });
    }
    let mut synced = 0i64;
    let mut errors = Vec::new();
    for board in boards {
        let board_id = providers::json_text(&board, "id").unwrap_or_default();
        let board_name = board
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Trello board")
            .trim()
            .chars()
            .take(200)
            .collect::<String>();
        if board_id.is_empty() {
            continue;
        }
        let desc = board.get("desc").and_then(Value::as_str).map(str::to_owned);
        let board_id_c = board_id.clone();
        let board_name_c = board_name.clone();
        let actor_c = actor.clone();
        let project_id = match app
            .write(move |tx| {
                let id = ensure_project(
                    tx,
                    &actor_c,
                    client_id,
                    "trello",
                    &board_id_c,
                    &board_name_c,
                    desc.as_deref(),
                )?;
                Ok(id)
            })
            .await
        {
            Ok(id) => id,
            Err(e) => {
                errors.push(format!("Error syncing board {board_name}: {}", e.message));
                continue;
            }
        };
        let cards_url = format!(
            "https://api.trello.com/1/boards/{board_id}/cards?key={}&token={}&filter=open",
            providers::url_encode(&api_key),
            providers::url_encode(&token)
        );
        let req = http::Request::get(cards_url);
        let Ok(reply) = providers::send(app, req).await else {
            continue;
        };
        if !reply.ok() {
            continue;
        }
        let cards: Vec<Value> = reply.json().unwrap_or_default();
        let mut list_names: HashMap<String, String> = HashMap::new();
        for card in cards {
            let card_id = providers::json_text(&card, "id").unwrap_or_default();
            if card_id.is_empty() {
                continue;
            }
            let name = card
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Card")
                .trim()
                .chars()
                .take(200)
                .collect::<String>();
            let list_id = providers::json_text(&card, "idList").unwrap_or_default();
            let status = if let Some(found) = list_names.get(&list_id) {
                found.clone()
            } else {
                let url = format!(
                    "https://api.trello.com/1/lists/{list_id}?key={}&token={}",
                    providers::url_encode(&api_key),
                    providers::url_encode(&token)
                );
                let mut mapped = "todo".to_owned();
                if let Ok(reply) = providers::send(app, http::Request::get(url)).await
                    && reply.ok()
                {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    let list_name = data
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    mapped = if list_name.contains("done")
                        || list_name.contains("completed")
                        || list_name.contains("closed")
                    {
                        "done".to_owned()
                    } else if list_name.contains("in progress")
                        || list_name.contains("doing")
                        || list_name.contains("active")
                    {
                        "in_progress".to_owned()
                    } else {
                        "todo".to_owned()
                    };
                }
                list_names.insert(list_id.clone(), mapped.clone());
                mapped
            };
            let desc = card.get("desc").and_then(Value::as_str).map(str::to_owned);
            let card_id_c = card_id.clone();
            let list_id_c = list_id.clone();
            let actor = actor.clone();
            match app
                .write(move |tx| {
                    ensure_task(
                        tx,
                        &actor,
                        project_id,
                        "trello",
                        &card_id_c,
                        &name,
                        desc.as_deref(),
                        &status,
                        json!({"trello_list_id": list_id_c}),
                    )?;
                    Ok(())
                })
                .await
            {
                Ok(()) => {}
                Err(e) => errors.push(format!("Error syncing card: {}", e.message)),
            }
        }
        synced += 1;
    }
    SyncResult {
        success: true,
        message: format!("Sync completed. Synced {synced} boards."),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

#[allow(clippy::type_complexity)]
async fn trello_push(
    app: &App,
    _integration: &Integration,
    _actor: &User,
    client_id: i64,
    api_key: &str,
    token: &str,
) -> SyncResult {
    // Push tasks of the import client's projects that carry the Trello marker (or match by name).
    let projects: Result<Vec<(i64, String, Option<String>)>> = app
        .read(move |r| {
            let mut q = r.prepare("SELECT id, name, custom_fields FROM projects WHERE client_id = ?1 AND status = 'active' ORDER BY id")?;
            let rows = q.query_map([client_id], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?, x.get::<_, Option<String>>(2)?))
            })?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await;
    let projects = match projects {
        Ok(list) => list,
        Err(e) => return SyncResult::failed(e.message),
    };
    let mut synced = 0i64;
    let mut errors = Vec::new();
    for (project_id, project_name, fields) in projects {
        let board_id = fields
            .as_deref()
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .and_then(|v| {
                let block = v.get("integration")?;
                if block.get("source").and_then(Value::as_str) == Some("trello") {
                    block.get("ref").and_then(Value::as_str).map(str::to_owned)
                } else {
                    None
                }
            });
        let Some(board_id) = board_id else {
            continue;
        };
        let lists_url = format!(
            "https://api.trello.com/1/boards/{board_id}/lists?key={}&token={}&filter=open",
            providers::url_encode(api_key),
            providers::url_encode(token)
        );
        let Ok(reply) = providers::send(app, http::Request::get(lists_url)).await else {
            continue;
        };
        if !reply.ok() {
            errors.push(format!("Could not get lists for board {project_name}"));
            continue;
        }
        let lists: Vec<Value> = reply.json().unwrap_or_default();
        let mut status_to_list: HashMap<String, String> = HashMap::new();
        for list in &lists {
            let name = list
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let id = providers::json_text(list, "id").unwrap_or_default();
            if name.contains("todo") || name.contains("to do") || name.contains("backlog") {
                status_to_list.insert("todo".to_owned(), id);
            } else if name.contains("in progress")
                || name.contains("doing")
                || name.contains("active")
            {
                status_to_list.insert("in_progress".to_owned(), id);
            } else if name.contains("done") || name.contains("completed") {
                status_to_list.insert("done".to_owned(), id);
            } else if name.contains("review") {
                status_to_list.insert("review".to_owned(), id);
            }
        }
        let default_list = lists
            .first()
            .and_then(|l| providers::json_text(l, "id"))
            .unwrap_or_default();
        let tasks: Result<Vec<(i64, String, Option<String>, String)>> = app
            .read(move |r| {
                let mut q = r.prepare("SELECT id, name, description, status FROM tasks WHERE project_id = ?1 ORDER BY id")?;
                let rows = q.query_map([project_id], |x| {
                    Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
                })?;
                Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
            })
            .await;
        let tasks = match tasks {
            Ok(list) => list,
            Err(e) => {
                errors.push(e.message);
                continue;
            }
        };
        for (task_id, name, desc, status) in tasks {
            let target_list = status_to_list
                .get(&status)
                .cloned()
                .unwrap_or_else(|| default_list.clone());
            if target_list.is_empty() {
                continue;
            }
            let card_id = app
                .read(move |r| {
                    let found: Option<String> = r
                        .query_row(
                            "SELECT external_id FROM integration_object_links
                             WHERE provider = 'trello' AND entity_type = 'task' AND entity_id = ?1",
                            [task_id],
                            |x| x.get(0),
                        )
                        .optional()?;
                    Ok(found)
                })
                .await;
            let card_id = match card_id {
                Ok(found) => found,
                Err(e) => {
                    errors.push(e.message);
                    continue;
                }
            };
            let body =
                json!({"name": name, "desc": desc.unwrap_or_default(), "idList": target_list});
            if let Some(card_id) = card_id {
                let url = format!(
                    "https://api.trello.com/1/cards/{card_id}?key={}&token={}",
                    providers::url_encode(api_key),
                    providers::url_encode(token)
                );
                let req = http::Request::new(http::Method::PUT, url)
                    .json(&body)
                    .map(|r| r.header("accept", "application/json"));
                match req {
                    Ok(req) => match providers::send(app, req).await {
                        Ok(reply) if reply.ok() => synced += 1,
                        Ok(reply) => errors.push(format!(
                            "Failed to update Trello card for task {task_id}: {}",
                            reply.status
                        )),
                        Err(e) => errors.push(e.message),
                    },
                    Err(e) => errors.push(e.message),
                }
            } else {
                let url = format!(
                    "https://api.trello.com/1/cards?key={}&token={}",
                    providers::url_encode(api_key),
                    providers::url_encode(token)
                );
                match http::Request::post(url).json(&body) {
                    Ok(req) => match providers::send(app, req).await {
                        Ok(reply) if reply.ok() => {
                            let data: Value = reply.json().unwrap_or(Value::Null);
                            let mut failed = None;
                            if let Some(new_id) = providers::json_text(&data, "id") {
                                let task_id_c = task_id;
                                let new_id_c = new_id.clone();
                                if let Err(e) = app
                                    .write(move |tx| {
                                        save_object_ref(
                                            tx, "trello", "task", task_id_c, &new_id_c,
                                        )?;
                                        Ok(())
                                    })
                                    .await
                                {
                                    failed = Some(e.message);
                                }
                            }
                            if let Some(message) = failed {
                                errors.push(format!(
                                    "Task {task_id}: card made but its link was not saved: {message}"
                                ));
                            } else {
                                synced += 1;
                            }
                        }
                        Ok(reply) => errors.push(format!(
                            "Failed to create Trello card for task {task_id}: {}",
                            reply.status
                        )),
                        Err(e) => errors.push(e.message),
                    },
                    Err(e) => errors.push(e.message),
                }
            }
        }
    }
    SyncResult {
        success: true,
        message: format!("Synced {synced} items to Trello"),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- GitHub OAuth

async fn github_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let (actor, client_id) = match sync_context(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let mut repos = string_list(&integration.config, "repositories");
    if repos.is_empty() {
        let req = http::Request::get("https://api.github.com/user/repos")
            .header("authorization", format!("token {token}"))
            .header("accept", "application/vnd.github.v3+json");
        match providers::send(app, req).await {
            Ok(reply) if reply.status == 200 => {
                let list: Vec<Value> = reply.json().unwrap_or_default();
                repos = list
                    .iter()
                    .take(10)
                    .filter_map(|r| {
                        let owner = r.pointer("/owner/login")?.as_str()?;
                        let name = r.get("name")?.as_str()?;
                        Some(format!("{owner}/{name}"))
                    })
                    .collect();
            }
            Ok(reply) if reply.status == 401 => {
                return SyncResult::failed(
                    "GitHub authentication failed. Please reconnect the integration.",
                );
            }
            Ok(reply) => {
                return SyncResult::failed(format!(
                    "Could not fetch repositories: {}",
                    reply.status
                ));
            }
            Err(e) => return SyncResult::failed(e.message),
        }
    }
    if repos.is_empty() {
        return SyncResult::failed("No repositories configured or found");
    }
    let mut synced = 0i64;
    let mut errors = Vec::new();
    for repo in repos {
        if !repo.contains('/') {
            errors.push(format!(
                "Invalid repository format: {repo} (expected owner/repo)"
            ));
            continue;
        }
        let repo_name = repo.clone();
        let actor_c = actor.clone();
        let project_id = match app
            .write(move |tx| {
                let id = ensure_project(
                    tx,
                    &actor_c,
                    client_id,
                    "github",
                    &repo_name,
                    &repo_name,
                    Some(&format!("GitHub repository: {repo_name}")),
                )?;
                Ok(id)
            })
            .await
        {
            Ok(id) => id,
            Err(e) => {
                errors.push(format!("Error creating project for {repo}: {}", e.message));
                continue;
            }
        };
        let url = format!("https://api.github.com/repos/{repo}/issues?state=open&per_page=100");
        let req = http::Request::get(url)
            .header("authorization", format!("token {token}"))
            .header("accept", "application/vnd.github.v3+json");
        let issues: Vec<Value> = match providers::send(app, req).await {
            Ok(reply) if reply.status == 200 => reply.json().unwrap_or_default(),
            Ok(reply) if reply.status == 404 => {
                errors.push(format!("Repository {repo} not found or access denied"));
                continue;
            }
            Ok(reply) if reply.status == 401 => {
                errors.push(format!("Authentication failed for repository {repo}"));
                continue;
            }
            Ok(reply) => {
                errors.push(format!(
                    "Error fetching issues for {repo}: {}",
                    reply.status
                ));
                continue;
            }
            Err(e) => {
                errors.push(format!("Connection error for {repo}: {}", e.message));
                continue;
            }
        };
        for issue in issues {
            if issue.get("pull_request").is_some() {
                continue;
            }
            let Some(number) = issue.get("number").and_then(Value::as_i64) else {
                continue;
            };
            let title = issue
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Issue")
                .trim()
                .chars()
                .take(180)
                .collect::<String>();
            let issue_ref = format!("{repo}#{number}");
            let body = issue
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            let html_url = issue.get("html_url").and_then(Value::as_str).unwrap_or("");
            let description = if html_url.is_empty() {
                body
            } else if body.is_empty() {
                format!("GitHub: {html_url}")
            } else {
                format!("{body}\n\nGitHub: {html_url}")
            };
            let status = if issue.get("state").and_then(Value::as_str) == Some("closed") {
                "done"
            } else {
                "todo"
            };
            let task_name = format!("#{number}: {title}");
            let extra = json!({
                "issue_number": number,
                "issue_id": issue.get("id").cloned().unwrap_or(Value::Null),
                "url": html_url,
                "repo": repo,
            });
            let repo_c = repo.clone();
            let issue_ref_c = issue_ref.clone();
            let actor = actor.clone();
            match app
                .write(move |tx| {
                    ensure_task(
                        tx,
                        &actor,
                        project_id,
                        "github",
                        &issue_ref_c,
                        &task_name,
                        if description.is_empty() { None } else { Some(&description) },
                        status,
                        json!({"issue_number": extra.get("issue_number"), "issue_id": extra.get("issue_id"), "url": extra.get("url"), "repo": repo_c}),
                    )?;
                    Ok(())
                })
                .await
            {
                Ok(()) => synced += 1,
                Err(e) => errors.push(format!("Error syncing issue #{number} in {repo}: {}", e.message)),
            }
        }
    }
    SyncResult {
        success: true,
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
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- GitLab

async fn gitlab_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let (actor, client_id) = match sync_context(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let base = {
        let from_cfg = text(&integration.config, "instance_url");
        if !from_cfg.is_empty() {
            from_cfg.trim_end_matches('/').to_owned()
        } else {
            let from_setting: String = app
                .read(|r| {
                    Ok(r.setting::<String>("gitlab_instance_url")
                        .unwrap_or_default())
                })
                .await
                .unwrap_or_default();
            let t = from_setting.trim().trim_end_matches('/').to_owned();
            if t.is_empty() {
                "https://gitlab.com".to_owned()
            } else {
                t
            }
        }
    };
    let mut repo_ids: Vec<i64> = string_list(&integration.config, "repository_ids")
        .iter()
        .filter_map(|s| s.parse::<i64>().ok())
        .collect();
    let mut errors = Vec::new();
    if repo_ids.is_empty() {
        let req = http::Request::get(format!(
            "{base}/api/v4/projects?membership=true&per_page=100"
        ))
        .header("authorization", format!("Bearer {token}"));
        match providers::send(app, req).await {
            Ok(reply) if reply.status == 200 => {
                let list: Vec<Value> = reply.json().unwrap_or_default();
                repo_ids = list
                    .iter()
                    .take(20)
                    .filter_map(|p| p.get("id").and_then(Value::as_i64))
                    .collect();
            }
            Ok(reply) => {
                return SyncResult::failed(format!(
                    "Could not list GitLab projects: HTTP {}",
                    reply.status
                ));
            }
            Err(e) => return SyncResult::failed(e.message),
        }
    }
    let mut synced = 0i64;
    let states = string_list(&integration.config, "issue_states");
    let state = if states.is_empty() {
        "opened".to_owned()
    } else if states.iter().any(|s| s == "all") {
        "all".to_owned()
    } else if states.iter().any(|s| s == "opened") {
        "opened".to_owned()
    } else {
        "closed".to_owned()
    };
    for repo_id in repo_ids {
        let req = http::Request::get(format!("{base}/api/v4/projects/{repo_id}"))
            .header("authorization", format!("Bearer {token}"));
        let project_data: Value = match providers::send(app, req).await {
            Ok(reply) if reply.status == 200 => reply.json().unwrap_or(Value::Null),
            Ok(reply) => {
                errors.push(format!("GitLab project {repo_id}: HTTP {}", reply.status));
                continue;
            }
            Err(e) => {
                errors.push(e.message);
                continue;
            }
        };
        let path = project_data
            .get("path_with_namespace")
            .and_then(Value::as_str)
            .or_else(|| project_data.get("name").and_then(Value::as_str))
            .map(|s| s.chars().take(200).collect::<String>())
            .unwrap_or_else(|| repo_id.to_string());
        let project_ref = repo_id.to_string();
        let path_c = path.clone();
        let project_desc = project_data
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("GitLab: {path}"));
        let actor_c = actor.clone();
        let project_id = match app
            .write(move |tx| {
                let id = ensure_project(
                    tx,
                    &actor_c,
                    client_id,
                    "gitlab",
                    &project_ref,
                    &path_c,
                    Some(&project_desc),
                )?;
                Ok(id)
            })
            .await
        {
            Ok(id) => id,
            Err(e) => {
                errors.push(format!("Error syncing repository {repo_id}: {}", e.message));
                continue;
            }
        };
        let url = format!("{base}/api/v4/projects/{repo_id}/issues?state={state}&per_page=100");
        let req = http::Request::get(url).header("authorization", format!("Bearer {token}"));
        let issues: Vec<Value> = match providers::send(app, req).await {
            Ok(reply) if reply.status == 200 => reply.json().unwrap_or_default(),
            Ok(reply) => {
                errors.push(format!(
                    "GitLab issues for project {repo_id}: HTTP {}",
                    reply.status
                ));
                continue;
            }
            Err(e) => {
                errors.push(e.message);
                continue;
            }
        };
        for issue in issues {
            let Some(iid) = issue.get("iid").and_then(Value::as_i64) else {
                continue;
            };
            let title = issue
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Issue")
                .trim()
                .chars()
                .take(180)
                .collect::<String>();
            let issue_ref = format!("{repo_id}:{iid}");
            let mut desc = issue
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            let web_url = issue.get("web_url").and_then(Value::as_str).unwrap_or("");
            if !web_url.is_empty() {
                if desc.is_empty() {
                    desc = format!("GitLab: {web_url}");
                } else {
                    desc = format!("{desc}\n\nGitLab: {web_url}");
                }
            }
            let state_name = issue
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let status = if state_name == "closed" || state_name == "merged" {
                "done"
            } else {
                "todo"
            };
            let task_name = format!("#{iid}: {title}");
            let issue_id = issue.get("id").cloned().unwrap_or(Value::Null);
            let web_url_c = web_url.to_owned();
            let actor = actor.clone();
            match app
                .write(move |tx| {
                    ensure_task(
                        tx,
                        &actor,
                        project_id,
                        "gitlab",
                        &issue_ref,
                        &task_name,
                        if desc.is_empty() { None } else { Some(&desc) },
                        status,
                        json!({
                            "gitlab_project_id": repo_id,
                            "iid": iid,
                            "id": issue_id,
                            "url": web_url_c,
                        }),
                    )?;
                    Ok(())
                })
                .await
            {
                Ok(()) => synced += 1,
                Err(e) => errors.push(format!("Error syncing issue: {}", e.message)),
            }
        }
    }
    SyncResult {
        success: true,
        message: format!("Sync completed. Upserted {synced} issue(s)."),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- Linear

async fn linear_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let key = creds
        .and_then(|c| c.access_token.clone())
        .unwrap_or_default();
    if key.is_empty() {
        return SyncResult::failed("No Linear API key. Save your key under Integrations → Linear.");
    }
    let (actor, client_id) = match sync_context(app, integration).await {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let team_keys = string_list(&integration.config, "linear_team_keys");
    let query = r#"
        query SyncIssues($after: String) {
          issues(first: 100, after: $after) {
            pageInfo { hasNextPage endCursor }
            nodes {
              id identifier title url team { key name } state { name }
            }
          }
        }
    "#;
    let mut all: Vec<Value> = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..20 {
        let body = json!({"query": query, "variables": {"after": after}});
        let req = match http::Request::post("https://api.linear.app/graphql")
            .header("authorization", key.clone())
            .json(&body)
        {
            Ok(r) => r,
            Err(e) => return SyncResult::failed(e.message),
        };
        let reply = match providers::send(app, req).await {
            Ok(r) => r,
            Err(e) => {
                return SyncResult::failed(format!("Linear sync fetch failed: {}", e.message));
            }
        };
        if reply.status >= 400 {
            return SyncResult::failed(format!("Linear API HTTP {}", reply.status));
        }
        let data: Value = match reply.json() {
            Ok(v) => v,
            Err(e) => return SyncResult::failed(e.message),
        };
        if data.get("errors").is_some() {
            return SyncResult::failed(format!("Linear GraphQL error: {}", data["errors"]));
        }
        let conn = data
            .pointer("/data/issues")
            .cloned()
            .unwrap_or_else(|| json!({}));
        for node in conn
            .get("nodes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let tk = node
                .pointer("/team/key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if !team_keys.is_empty() && !team_keys.contains(&tk) {
                continue;
            }
            all.push(node);
        }
        let has_next = conn
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !has_next {
            break;
        }
        after = conn
            .pointer("/pageInfo/endCursor")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
    let mut synced = 0i64;
    let mut errors = Vec::new();
    let mut projects: HashMap<String, i64> = HashMap::new();
    for node in all {
        let Some(issue_id) = providers::json_text(&node, "id") else {
            continue;
        };
        let team_key = node
            .pointer("/team/key")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        let team_name = node
            .pointer("/team/name")
            .and_then(Value::as_str)
            .unwrap_or(&team_key)
            .to_owned();
        let reference = if team_key == "unknown" {
            team_name.clone()
        } else {
            format!("{team_key}:{team_name}")
        };
        let project_id = if let Some(id) = projects.get(&reference) {
            *id
        } else {
            let display = format!(
                "Linear / {}",
                if team_name.is_empty() {
                    team_key.as_str()
                } else {
                    team_name.as_str()
                }
            );
            let reference_c = reference.clone();
            let display_c = display.clone();
            let team_key_c = team_key.clone();
            let actor_c = actor.clone();
            let id = match app
                .write(move |tx| {
                    let id = ensure_project(
                        tx,
                        &actor_c,
                        client_id,
                        "linear",
                        &reference_c,
                        &display_c,
                        Some(&format!("Linear workspace team {team_key_c}")),
                    )?;
                    Ok(id)
                })
                .await
            {
                Ok(id) => id,
                Err(e) => {
                    errors.push(format!("Project create: {}", e.message));
                    continue;
                }
            };
            projects.insert(reference, id);
            id
        };
        let title = node
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .trim()
            .chars()
            .take(500)
            .collect::<String>();
        let identifier =
            providers::json_text(&node, "identifier").unwrap_or_else(|| issue_id.clone());
        let url = node
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let state = node
            .pointer("/state/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let status = if matches!(
            state.as_str(),
            "done" | "completed" | "canceled" | "cancelled"
        ) {
            "done"
        } else {
            "todo"
        };
        let name = format!("{identifier}: {title}");
        let issue_id_c = issue_id.clone();
        let identifier_c = identifier.clone();
        let url_c = url.clone();
        let actor = actor.clone();
        match app
            .write(move |tx| {
                ensure_task(
                    tx,
                    &actor,
                    project_id,
                    "linear",
                    &issue_id_c,
                    &name,
                    if url_c.is_empty() { None } else { Some(&url_c) },
                    status,
                    json!({"identifier": identifier_c, "url": url_c}),
                )?;
                Ok(())
            })
            .await
        {
            Ok(()) => synced += 1,
            Err(e) => errors.push(format!("{identifier}: {}", e.message)),
        }
    }
    SyncResult {
        success: true,
        message: format!("Processed {} Linear issues.", synced),
        synced_count: synced,
        synced_items: Some(synced),
        errors,
        ..SyncResult::default()
    }
}

// ---------------------------------------------------------------------------- Microsoft Teams

async fn teams_sync(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> SyncResult {
    let token = match providers::access_token(app, integration, creds).await {
        Ok(t) => t,
        Err(e) => return SyncResult::failed(e.message),
    };
    let req = http::Request::get("https://graph.microsoft.com/v1.0/me/joinedTeams")
        .header("authorization", format!("Bearer {token}"));
    match providers::send(app, req).await {
        Ok(reply) if reply.ok() => {
            let data: Value = reply.json().unwrap_or(Value::Null);
            let count = data
                .get("value")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0) as i64;
            SyncResult {
                success: true,
                message: format!("Sync completed. Found {count} teams."),
                synced_count: count,
                synced_items: Some(count),
                errors: Vec::new(),
                ..SyncResult::default()
            }
        }
        Ok(reply) => SyncResult::failed(format!("API returned status {}", reply.status)),
        Err(e) => SyncResult::failed(format!("Sync failed: {}", e.message)),
    }
}

#[allow(dead_code)]
fn _keep(_: &Map<String, Value>) {}
