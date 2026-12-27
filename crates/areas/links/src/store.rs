//! Reading and writing the tables of the `links` area: `integrations`, `integration_credentials`,
//! `integration_events`, `integration_sync_errors`, `integration_external_event_links`,
//! `activitywatch_rules`, `payroll_export_templates`, `payroll_sync_logs` and `email_messages`.

use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Error, Instant, Reader, Result, Tx, User};

/// Credentials of a provider that are stored in the `settings` table (the old `Settings` columns).
pub const CREDENTIAL_SETTINGS: &[(&str, &str, &str)] = &[
    ("jira", "jira_client_id", "jira_client_secret"),
    ("slack", "slack_client_id", "slack_client_secret"),
    ("github", "github_client_id", "github_client_secret"),
    (
        "microsoft_teams",
        "microsoft_teams_client_id",
        "microsoft_teams_client_secret",
    ),
    ("asana", "asana_client_id", "asana_client_secret"),
    ("gitlab", "gitlab_client_id", "gitlab_client_secret"),
    (
        "quickbooks",
        "quickbooks_client_id",
        "quickbooks_client_secret",
    ),
    ("xero", "xero_client_id", "xero_client_secret"),
    ("sage", "sage_client_id", "sage_client_secret"),
    ("gusto", "gusto_client_id", "gusto_client_secret"),
    ("adp", "adp_client_id", "adp_client_secret"),
    ("gmail", "gmail_client_id", "gmail_client_secret"),
    (
        "google_calendar",
        "google_calendar_client_id",
        "google_calendar_client_secret",
    ),
    (
        "outlook_calendar",
        "outlook_calendar_client_id",
        "outlook_calendar_client_secret",
    ),
    (
        "outlook_email",
        "outlook_email_client_id",
        "outlook_email_client_secret",
    ),
];

/// Keys of `integrations.config` that hold a secret. They are sealed in the database and never
/// sent back to a screen.
pub const SECRET_CONFIG_KEYS: &[&str] = &[
    "github_token",
    "webhook_secret",
    "bot_token",
    "signing_secret",
    "password",
    "access_token",
    "refresh_token",
    "client_secret",
    "trello_token",
    "api_key",
];

/// Keys of `integrations.config` that are internal state, not configuration.
pub const HIDDEN_CONFIG_KEYS: &[&str] = &[
    "oauth_state",
    "oauth_state_timestamp",
    "last_scheduled_sync_at",
    "last_daily_summary_date",
    "last_export_path",
    "last_export_content",
];

/// Providers whose integration row belongs to one person (as in the old program).
pub const PER_USER_PROVIDERS: &[&str] = &[
    "google_calendar",
    "caldav_calendar",
    "activitywatch",
    "github_connector",
    "slack_connector",
];

#[derive(Debug, Clone, Serialize, TS)]
pub struct Integration {
    pub id: i64,
    pub name: String,
    pub provider: String,
    pub user_id: Option<i64>,
    pub is_global: bool,
    pub is_active: bool,
    pub config: Value,
    /// Config keys that hold a stored secret (the value itself is never sent).
    pub secret_fields: Vec<String>,
    pub last_sync_at: Option<Instant>,
    pub last_sync_status: Option<String>,
    pub last_error: Option<String>,
    pub has_credentials: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IntegrationEvent {
    pub id: i64,
    pub integration_id: i64,
    pub event_type: String,
    pub status: String,
    pub message: Option<String>,
    pub event_metadata: Value,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CredentialInfo {
    pub token_type: String,
    pub scope: Option<String>,
    pub expires_at: Option<Instant>,
    pub is_expired: bool,
    pub needs_refresh: bool,
    pub extra_data: Value,
    pub has_access_token: bool,
    pub has_refresh_token: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IntegrationSyncError {
    pub id: i64,
    pub connector: String,
    pub entity_type: String,
    pub entity_id: Option<i64>,
    pub error_message: String,
    pub retry_count: i64,
    pub resolved: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_retry_at: Option<Instant>,
}

#[derive(Debug, Clone)]
pub struct Credentials {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub token_type: String,
    pub expires_at: Option<Instant>,
    pub scope: Option<String>,
    pub extra_data: Value,
}

impl Credentials {
    pub fn is_expired(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|e| now >= e)
    }

    pub fn needs_refresh(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|e| now >= e.add_seconds(-300)) && self.refresh_token.is_some()
    }
}

fn parse_config(text: Option<String>) -> Value {
    let raw = text.unwrap_or_default();
    if raw.trim().is_empty() {
        return json!({});
    }
    match serde_json::from_str::<Value>(&raw) {
        Ok(v) if v.is_object() => v,
        _ => json!({}),
    }
}

/// Opens every sealed string in a config value (for use inside the program only).
pub fn open_config(r: &Reader, value: &Value) -> Result<Value> {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), open_config(r, v)?);
            }
            Ok(Value::Object(out))
        }
        Value::Array(list) => {
            let mut out = Vec::with_capacity(list.len());
            for v in list {
                out.push(open_config(r, v)?);
            }
            Ok(Value::Array(out))
        }
        Value::String(text) if text.starts_with("sealed:v1:") => Ok(Value::String(r.unseal(text)?)),
        other => Ok(other.clone()),
    }
}

/// Closes the secrets of a config value before it is written.
pub fn seal_config(tx: &Tx, value: &Value) -> Result<Value> {
    let mut out = value.clone();
    if let Value::Object(map) = &mut out {
        for key in SECRET_CONFIG_KEYS {
            if let Some(Value::String(text)) = map.get_mut(*key)
                && !text.is_empty()
                && !text.starts_with("sealed:v1:")
            {
                *text = tx.seal(text)?;
            }
        }
    }
    Ok(out)
}

/// The config that a screen may see: secrets and internal state left out.
pub fn clean_config(config: &Value) -> (Value, Vec<String>) {
    let mut clean = Map::new();
    let mut secrets = Vec::new();
    if let Value::Object(map) = config {
        for (key, value) in map {
            if SECRET_CONFIG_KEYS.contains(&key.as_str()) {
                let set = match value {
                    Value::String(s) => !s.is_empty(),
                    Value::Null => false,
                    _ => true,
                };
                if set {
                    secrets.push(key.clone());
                }
                continue;
            }
            if HIDDEN_CONFIG_KEYS.contains(&key.as_str()) {
                continue;
            }
            clean.insert(key.clone(), value.clone());
        }
    }
    (Value::Object(clean), secrets)
}

const INTEGRATION_COLUMNS: &str =
    "i.id, i.name, i.provider, i.user_id, i.is_global, i.is_active, i.config,
    i.last_sync_at, i.last_sync_status, i.last_error, i.created_at, i.updated_at,
    EXISTS (SELECT 1 FROM integration_credentials c WHERE c.integration_id = i.id)";

fn integration_from_row(r: &Reader, row: &Row, opened: bool) -> Result<Integration> {
    let raw_config: Option<String> = row.get(6)?;
    let stored = parse_config(raw_config);
    let config = if opened {
        open_config(r, &stored)?
    } else {
        clean_config(&stored).0
    };
    let raw_for_secrets = if opened {
        config.clone()
    } else {
        stored.clone()
    };
    let (_, secret_fields) = clean_config(&raw_for_secrets);
    Ok(Integration {
        id: row.get(0)?,
        name: row.get(1)?,
        provider: row.get(2)?,
        user_id: row.get(3)?,
        is_global: row.get(4)?,
        is_active: row.get(5)?,
        config,
        secret_fields,
        last_sync_at: row.get(7)?,
        last_sync_status: row.get(8)?,
        last_error: row.get(9)?,
        has_credentials: row.get(12)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

/// One integration with secrets opened, for the program itself.
pub fn find_opened(r: &Reader, id: i64) -> Result<Option<Integration>> {
    let sql = format!("SELECT {INTEGRATION_COLUMNS} FROM integrations i WHERE i.id = ?1");
    Ok(r.query_row(&sql, [id], |row| {
        integration_from_row(r, row, true)
            .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    })
    .optional()?)
}

/// One integration as a screen sees it.
pub fn find(r: &Reader, id: i64) -> Result<Option<Integration>> {
    let sql = format!("SELECT {INTEGRATION_COLUMNS} FROM integrations i WHERE i.id = ?1");
    Ok(r.query_row(&sql, [id], |row| {
        integration_from_row(r, row, false)
            .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    })
    .optional()?)
}

/// A row the person may see: a global one, their own, or any for an admin.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<Integration> {
    let found = find(r, id)?.ok_or_else(|| Error::not_found("Integration not found"))?;
    if found.is_global || found.user_id == Some(user.id) || user.is_admin {
        Ok(found)
    } else {
        Err(Error::not_found("Integration not found"))
    }
}

/// Same as [`visible`], with secrets opened.
pub fn visible_opened(r: &Reader, user: &User, id: i64) -> Result<Integration> {
    let found = find_opened(r, id)?.ok_or_else(|| Error::not_found("Integration not found"))?;
    if found.is_global || found.user_id == Some(user.id) || user.is_admin {
        Ok(found)
    } else {
        Err(Error::not_found("Integration not found"))
    }
}

/// All integrations that a person may see: global and own. `all` gives every row (admin views).
pub fn list(r: &Reader, user: &User, all: bool) -> Result<Vec<Integration>> {
    let sql = if all {
        format!(
            "SELECT {INTEGRATION_COLUMNS} FROM integrations i ORDER BY i.is_global DESC, i.created_at DESC, i.id DESC"
        )
    } else {
        format!(
            "SELECT {INTEGRATION_COLUMNS} FROM integrations i
             WHERE i.is_global = 1 OR i.user_id = ?1
             ORDER BY i.is_global DESC, i.created_at DESC, i.id DESC"
        )
    };
    let map = |row: &Row| -> twb_core::rusqlite::Result<Integration> {
        integration_from_row(r, row, false)
            .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    };
    let mut q = r.prepare(&sql)?;
    let rows = if all {
        q.query_map([], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?
    } else {
        q.query_map([user.id], map)?
            .collect::<std::result::Result<Vec<_>, _>>()?
    };
    Ok(rows)
}

/// The row of a provider for a person or for the whole office.
pub fn find_by_provider(
    r: &Reader,
    provider: &str,
    user_id: Option<i64>,
    is_global: bool,
) -> Result<Option<Integration>> {
    let sql = if is_global {
        format!(
            "SELECT {INTEGRATION_COLUMNS} FROM integrations i
             WHERE i.provider = ?1 AND i.is_global = 1 ORDER BY i.id LIMIT 1"
        )
    } else {
        format!(
            "SELECT {INTEGRATION_COLUMNS} FROM integrations i
             WHERE i.provider = ?1 AND i.user_id = ?2 AND i.is_global = 0 ORDER BY i.id LIMIT 1"
        )
    };
    let map = |row: &Row| -> twb_core::rusqlite::Result<Integration> {
        integration_from_row(r, row, true)
            .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    };
    let found = if is_global {
        r.query_row(&sql, [provider], map).optional()?
    } else {
        r.query_row(&sql, params![provider, user_id.unwrap_or(0)], map)
            .optional()?
    };
    Ok(found)
}

/// Provider key used for this row when it must be created.
pub fn is_per_user(provider: &str) -> bool {
    PER_USER_PROVIDERS.contains(&provider)
}

/// Finds or makes the integration row of a provider. Logs and announces a new row.
pub fn ensure(
    tx: &Tx,
    provider: &str,
    display_name: &str,
    user_id: Option<i64>,
    is_global: bool,
) -> Result<Integration> {
    if let Some(found) = find_by_provider(tx, provider, user_id, is_global)? {
        return Ok(found);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO integrations (name, provider, user_id, is_global, is_active, config, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, '{}', ?5, ?5)",
        params![display_name, provider, if is_global { None } else { user_id }, is_global, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("integration", id, display_name).after(&json!({
            "provider": provider, "is_global": is_global, "user_id": user_id
        })),
    )?;
    tx.event(
        "integration.created",
        json!({"id": id, "integration_id": id, "provider": provider, "user_id": user_id, "is_global": is_global}),
    )?;
    find_opened(tx, id)?.ok_or_else(|| Error::internal("integration row disappeared"))
}

type RawCredentialRow = (
    Option<String>,
    Option<String>,
    String,
    Option<Instant>,
    Option<String>,
    Option<String>,
);

pub fn credentials(r: &Reader, integration_id: i64) -> Result<Option<Credentials>> {
    let row: Option<RawCredentialRow> = r
        .query_row(
            "SELECT access_token, refresh_token, token_type, expires_at, scope, extra_data
             FROM integration_credentials WHERE integration_id = ?1 ORDER BY id LIMIT 1",
            [integration_id],
            |x| {
                Ok((
                    x.get(0)?,
                    x.get(1)?,
                    x.get(2)?,
                    x.get(3)?,
                    x.get(4)?,
                    x.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((access, refresh, token_type, expires_at, scope, extra)) = row else {
        return Ok(None);
    };
    let open = |v: Option<String>| -> Result<Option<String>> {
        match v {
            Some(text) if !text.is_empty() => Ok(Some(r.unseal(&text)?)),
            _ => Ok(None),
        }
    };
    let extra_data = extra
        .as_deref()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .unwrap_or_else(|| json!({}));
    Ok(Some(Credentials {
        access_token: open(access)?,
        refresh_token: open(refresh)?,
        token_type,
        expires_at,
        scope,
        extra_data,
    }))
}

pub fn credential_info(r: &Reader, integration_id: i64) -> Result<Option<CredentialInfo>> {
    let Some(c) = credentials(r, integration_id)? else {
        return Ok(None);
    };
    let now = r.now();
    let is_expired = c.is_expired(now);
    let needs_refresh = c.needs_refresh(now);
    let has_access_token = c.access_token.is_some();
    let has_refresh_token = c.refresh_token.is_some();
    Ok(Some(CredentialInfo {
        token_type: c.token_type,
        scope: c.scope,
        expires_at: c.expires_at,
        is_expired,
        needs_refresh,
        extra_data: c.extra_data,
        has_access_token,
        has_refresh_token,
    }))
}

#[derive(Debug, Default)]
pub struct NewCredentials {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at: Option<Instant>,
    pub token_type: Option<String>,
    pub scope: Option<String>,
    pub extra_data: Option<Value>,
}

/// Saves (or replaces) the credentials of an integration, sealed. Marks the integration active.
pub fn save_credentials(tx: &Tx, integration_id: i64, new: NewCredentials) -> Result<()> {
    let integration = find_opened(tx, integration_id)?
        .ok_or_else(|| Error::not_found("Integration not found"))?;
    let seal_opt = |v: Option<String>| -> Result<Option<String>> {
        match v {
            Some(text) if !text.is_empty() && !text.starts_with("sealed:v1:") => {
                Ok(Some(tx.seal(&text)?))
            }
            other => Ok(other),
        }
    };
    let access = seal_opt(new.access_token)?;
    let refresh = seal_opt(new.refresh_token)?;
    let token_type = new.token_type.unwrap_or_else(|| "Bearer".to_owned());
    let extra = new.extra_data.unwrap_or_else(|| json!({}));
    let now = tx.now();
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM integration_credentials WHERE integration_id = ?1 ORDER BY id LIMIT 1",
            [integration_id],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        tx.execute(
            "UPDATE integration_credentials SET access_token = ?1, refresh_token = ?2, token_type = ?3,
             expires_at = ?4, scope = ?5, extra_data = ?6, updated_at = ?7 WHERE id = ?8",
            params![
                access,
                refresh,
                token_type,
                new.expires_at,
                new.scope,
                extra.to_string(),
                now,
                id
            ],
        )?;
    } else {
        tx.execute(
            "INSERT INTO integration_credentials (integration_id, access_token, refresh_token, token_type,
                 expires_at, scope, extra_data, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                integration_id,
                access,
                refresh,
                token_type,
                new.expires_at,
                new.scope,
                extra.to_string(),
                now
            ],
        )?;
    }
    tx.execute(
        "UPDATE integrations SET is_active = 1, updated_at = ?2 WHERE id = ?1",
        params![integration_id, now],
    )?;
    tx.log(
        Change::updated("integration", integration_id, &integration.name)
            .after(&json!({"credentials_saved": true, "scope": new.scope})),
    )?;
    tx.event(
        "integration.updated",
        json!({"id": integration_id, "integration_id": integration_id, "provider": integration.provider, "action": "credentials"}),
    )?;
    Ok(())
}

pub fn clear_credentials(tx: &Tx, integration_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM integration_credentials WHERE integration_id = ?1",
        [integration_id],
    )?;
    tx.execute(
        "UPDATE integrations SET is_active = 0, updated_at = ?2 WHERE id = ?1",
        params![integration_id, tx.now()],
    )?;
    Ok(())
}

/// Saves the config (sealed) and touches `updated_at`.
pub fn save_config(tx: &Tx, integration_id: i64, config: &Value) -> Result<()> {
    let old = find_opened(tx, integration_id)?
        .ok_or_else(|| Error::not_found("Integration not found"))?;
    let sealed = seal_config(tx, config)?;
    let now = tx.now();
    tx.execute(
        "UPDATE integrations SET config = ?2, updated_at = ?3 WHERE id = ?1",
        params![integration_id, sealed.to_string(), now],
    )?;
    tx.log(
        Change::updated("integration", integration_id, &old.name)
            .before(&clean_config(&old.config).0)
            .after(&clean_config(config).0),
    )?;
    tx.event(
        "integration.updated",
        json!({"id": integration_id, "integration_id": integration_id, "provider": old.provider, "action": "config"}),
    )?;
    Ok(())
}

/// Sets whether the integration is usable and the last error, as the old setup pages did.
pub fn set_active(
    tx: &Tx,
    integration_id: i64,
    active: bool,
    last_error: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE integrations SET is_active = ?2, last_error = ?3, updated_at = ?4 WHERE id = ?1",
        params![integration_id, active, last_error, tx.now()],
    )?;
    Ok(())
}

/// Sets active and the last sync result.
pub fn set_sync_result(
    tx: &Tx,
    integration_id: i64,
    success: bool,
    message: Option<&str>,
) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE integrations SET last_sync_at = ?2, last_sync_status = ?3, last_error = ?4, updated_at = ?2
         WHERE id = ?1",
        params![
            integration_id,
            now,
            if success { "success" } else { "error" },
            if success { None } else { message }
        ],
    )?;
    Ok(())
}

pub fn log_event(
    tx: &Tx,
    integration_id: i64,
    event_type: &str,
    success: bool,
    message: Option<&str>,
    metadata: Value,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO integration_events (integration_id, event_type, status, message, event_metadata, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            integration_id,
            event_type,
            if success { "success" } else { "error" },
            message,
            metadata.to_string(),
            tx.now()
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn events(r: &Reader, integration_id: i64, limit: i64) -> Result<Vec<IntegrationEvent>> {
    let mut q = r.prepare(
        "SELECT id, integration_id, event_type, status, message, event_metadata, created_at
         FROM integration_events WHERE integration_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![integration_id, limit], |x| {
        let meta: Option<String> = x.get(5)?;
        Ok(IntegrationEvent {
            id: x.get(0)?,
            integration_id: x.get(1)?,
            event_type: x.get(2)?,
            status: x.get(3)?,
            message: x.get(4)?,
            event_metadata: meta
                .as_deref()
                .and_then(|t| serde_json::from_str(t).ok())
                .unwrap_or_else(|| json!({})),
            created_at: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Records a dead-letter sync error (old `IntegrationSyncError.record`).
pub fn record_sync_error(
    tx: &Tx,
    connector: &str,
    entity_type: &str,
    entity_id: Option<i64>,
    message: &str,
) -> Result<i64> {
    let text: String = message.chars().take(4000).collect();
    let now = tx.now();
    tx.execute(
        "INSERT INTO integration_sync_errors (connector, entity_type, entity_id, error_message, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![connector, entity_type, entity_id, text, now],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn unresolved_sync_errors(r: &Reader, limit: i64) -> Result<Vec<IntegrationSyncError>> {
    let mut q = r.prepare(
        "SELECT id, connector, entity_type, entity_id, error_message, retry_count, resolved,
                created_at, updated_at, last_retry_at
         FROM integration_sync_errors WHERE resolved = 0 ORDER BY created_at DESC, id DESC LIMIT ?1",
    )?;
    let rows = q.query_map([limit], |x| {
        Ok(IntegrationSyncError {
            id: x.get(0)?,
            connector: x.get(1)?,
            entity_type: x.get(2)?,
            entity_id: x.get(3)?,
            error_message: x.get(4)?,
            retry_count: x.get(5)?,
            resolved: x.get(6)?,
            created_at: x.get(7)?,
            updated_at: x.get(8)?,
            last_retry_at: x.get(9)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn sync_error(r: &Reader, id: i64) -> Result<IntegrationSyncError> {
    let found = r
        .query_row(
            "SELECT id, connector, entity_type, entity_id, error_message, retry_count, resolved,
                    created_at, updated_at, last_retry_at
             FROM integration_sync_errors WHERE id = ?1",
            [id],
            |x| {
                Ok(IntegrationSyncError {
                    id: x.get(0)?,
                    connector: x.get(1)?,
                    entity_type: x.get(2)?,
                    entity_id: x.get(3)?,
                    error_message: x.get(4)?,
                    retry_count: x.get(5)?,
                    resolved: x.get(6)?,
                    created_at: x.get(7)?,
                    updated_at: x.get(8)?,
                    last_retry_at: x.get(9)?,
                })
            },
        )
        .optional()?;
    found.ok_or_else(|| Error::not_found("Sync error not found"))
}

/// A reference to an external row, stored in `integration_metadata` of an invoice or expense.
pub fn integration_ref(meta: Option<&str>, provider: &str, key: &str) -> Option<String> {
    let value: Value = meta.and_then(|t| serde_json::from_str(t).ok())?;
    let found = value.get(provider)?.get(key)?;
    match found {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

pub fn set_integration_ref(meta: Option<&str>, provider: &str, key: &str, stored: &str) -> Value {
    let mut value: Value = meta
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_else(|| json!({}));
    if !value.is_object() {
        value = json!({});
    }
    let object = value.as_object_mut().expect("object");
    let entry = object
        .entry(provider.to_owned())
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    if let Some(map) = entry.as_object_mut() {
        map.insert(key.to_owned(), Value::String(stored.to_owned()));
    }
    value
}

/// Looks for the active integration of a provider that is shared by the office.
pub fn active_global(r: &Reader, provider: &str) -> Result<Option<Integration>> {
    let sql = format!(
        "SELECT {INTEGRATION_COLUMNS} FROM integrations i
         WHERE i.provider = ?1 AND i.is_active = 1 ORDER BY i.is_global DESC, i.id LIMIT 1"
    );
    let map = |row: &Row| -> twb_core::rusqlite::Result<Integration> {
        integration_from_row(r, row, true)
            .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    };
    Ok(r.query_row(&sql, [provider], map).optional()?)
}

/// Credentials of a provider stored in the office settings (the old `get_integration_credentials`).
pub fn settings_credentials(r: &Reader, provider: &str) -> Result<(String, String)> {
    if provider == "trello" {
        let key: String = r.setting("trello_api_key")?;
        let secret = r.secret_setting("trello_api_secret").unwrap_or_default();
        return Ok((key.trim().to_owned(), secret));
    }
    if let Some((_, id_key, secret_key)) =
        CREDENTIAL_SETTINGS.iter().find(|(p, _, _)| *p == provider)
    {
        // Some of the settings exist as columns of the old settings table; the others were declared
        // by this area. Both are read the same way.
        let id = r.setting::<String>(id_key).unwrap_or_default();
        let secret = r.secret_setting(secret_key).unwrap_or_default();
        let mut id = id.trim().to_owned();
        let mut secret = secret.trim().to_owned();
        if provider == "gmail" && id.is_empty() {
            id = r
                .setting::<String>("google_calendar_client_id")
                .unwrap_or_default()
                .trim()
                .to_owned();
            if secret.is_empty() {
                secret = r
                    .secret_setting("google_calendar_client_secret")
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
            }
        }
        if provider == "outlook_email" && id.is_empty() {
            id = r
                .setting::<String>("microsoft_teams_client_id")
                .unwrap_or_default()
                .trim()
                .to_owned();
            if secret.is_empty() {
                secret = r
                    .secret_setting("microsoft_teams_client_secret")
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
            }
        }
        return Ok((id, secret));
    }
    Ok((String::new(), String::new()))
}

/// Saves client id and secret of a provider into the office settings.
pub fn save_settings_credentials(
    tx: &Tx,
    provider: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
) -> Result<()> {
    if provider == "trello" {
        if let Some(id) = client_id {
            tx.set_setting("trello_api_key", id.trim())?;
        }
        if let Some(secret) = client_secret.filter(|s| !s.trim().is_empty()) {
            tx.set_setting("trello_api_secret", secret.trim())?;
        }
        return Ok(());
    }
    if let Some((_, id_key, secret_key)) =
        CREDENTIAL_SETTINGS.iter().find(|(p, _, _)| *p == provider)
    {
        if let Some(id) = client_id {
            tx.set_setting(id_key, id.trim())?;
        }
        if let Some(secret) = client_secret.filter(|s| !s.trim().is_empty()) {
            tx.set_setting(secret_key, secret.trim())?;
        }
    }
    Ok(())
}

/// The provider settings that this area declares itself (not columns of the old settings table).
pub fn extra_credential_settings(r: &Reader, provider: &str) -> Result<Value> {
    if provider == "trello" {
        let id = r.setting::<String>("trello_api_key").unwrap_or_default();
        let secret_set = !r
            .secret_setting("trello_api_secret")
            .unwrap_or_default()
            .is_empty();
        return Ok(json!({
            "client_id": id,
            "api_key": id,
            "secret_set": secret_set,
            "tenant_id": "",
            "instance_url": "",
        }));
    }
    if let Some((_, id_key, secret_key)) =
        CREDENTIAL_SETTINGS.iter().find(|(p, _, _)| *p == provider)
    {
        let id = r.setting::<String>(id_key).unwrap_or_default();
        let secret_set = !r.secret_setting(secret_key).unwrap_or_default().is_empty();
        let tenant_id = match provider {
            "microsoft_teams" => r
                .setting::<String>("microsoft_teams_tenant_id")
                .unwrap_or_default(),
            "outlook_calendar" => r
                .setting::<String>("outlook_calendar_tenant_id")
                .unwrap_or_default(),
            _ => String::new(),
        };
        let instance_url = if provider == "gitlab" {
            r.setting::<String>("gitlab_instance_url")
                .unwrap_or_default()
        } else {
            String::new()
        };
        return Ok(json!({
            "client_id": id,
            "secret_set": secret_set,
            "tenant_id": tenant_id,
            "instance_url": instance_url,
        }));
    }
    Ok(json!({}))
}

/// Saves one integration event and the integration's sync status in one step.
pub fn finish_sync(
    tx: &Tx,
    integration_id: i64,
    result: &crate::providers::SyncResult,
    trigger: &str,
) -> Result<()> {
    let integration = find_opened(tx, integration_id)?
        .ok_or_else(|| Error::not_found("Integration not found"))?;
    set_sync_result(tx, integration_id, result.success, Some(&result.message))?;
    let count = result.synced_count();
    log_event(
        tx,
        integration_id,
        "sync",
        result.success,
        Some(&result.message),
        json!({
            "synced_count": count,
            "synced_items": count,
            "errors": result.errors,
            "trigger": trigger,
        }),
    )?;
    let name = if result.success {
        "integration.synced"
    } else {
        "integration.error"
    };
    tx.event(
        name,
        json!({
            "id": integration_id,
            "integration_id": integration_id,
            "provider": integration.provider,
            "success": result.success,
            "synced_count": count,
        }),
    )?;
    Ok(())
}

/// Listener for `integration.slack_attendance.ensure` (the Slack attendance connector of belgium):
/// makes the global integration row when it is not there and gives its id.
pub fn on_slack_attendance_ensure(tx: &Tx, _payload: &Value) -> Result<Value> {
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM integrations WHERE provider = 'slack_attendance' AND is_global = 1 ORDER BY id LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(json!(id));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO integrations (name, provider, user_id, is_global, is_active, config,
             created_at, updated_at)
         VALUES (?1, ?2, NULL, 1, 0, '{}', ?3, ?3)",
        params!["Slack Attendance", "slack_attendance", now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("integration", id, "Slack Attendance")
            .after(&json!({"provider": "slack_attendance", "is_active": false})),
    )?;
    Ok(json!(id))
}

/// Listener for `integration.slack_attendance.save` (the Slack attendance connector of belgium):
/// saves the sealed configuration of the global row.
pub fn on_slack_attendance_save(tx: &Tx, payload: &Value) -> Result<Value> {
    let id = payload
        .get("id")
        .and_then(Value::as_i64)
        .ok_or_else(|| Error::internal("integration.slack_attendance.save needs id"))?;
    let config = payload
        .get("config")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::internal("integration.slack_attendance.save needs config"))?;
    let active = payload
        .get("is_active")
        .and_then(Value::as_bool)
        .ok_or_else(|| Error::internal("integration.slack_attendance.save needs is_active"))?;
    tx.execute(
        "UPDATE integrations SET config = ?1, is_active = ?2, updated_at = ?3 WHERE id = ?4",
        params![config, active, tx.now(), id],
    )?;
    Ok(Value::Null)
}
