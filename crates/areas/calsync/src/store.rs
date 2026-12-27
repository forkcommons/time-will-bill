//! Reading and writing the tables of calendar sync: `calendar_integrations`, `calendar_sync_events`,
//! `calendar_proposals`, `calendar_event_links`, `calendar_oauth_states`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{
    Audience, Change, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User,
    list,
};

pub use crate::rules::SyncSettings;
use crate::rules::{Direction, Provider};

// ---------------------------------------------------------------- integrations

#[derive(Debug, Clone, Serialize, TS)]
pub struct Integration {
    pub id: i64,
    pub user_id: i64,
    pub provider: Provider,
    pub calendar_id: Option<String>,
    pub calendar_name: Option<String>,
    pub sync_settings: SyncSettings,
    pub is_active: bool,
    pub last_sync_at: Option<Instant>,
    pub last_sync_status: Option<String>,
    pub last_sync_error: Option<String>,
    pub has_credentials: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// A row with its sealed tokens, for the code that talks to the calendar (never sent to a screen).
#[derive(Debug, Clone)]
pub struct StoredIntegration {
    pub integration: Integration,
    pub sealed_access: String,
    pub sealed_refresh: String,
    pub token_expires_at: Option<Instant>,
    /// Google `nextSyncToken` or Microsoft Graph `@odata.deltaLink` of the last good sync.
    pub sync_token: Option<String>,
}

const COLS: &str = "id, user_id, provider, calendar_id, calendar_name, sync_settings, is_active,
    last_sync_at, last_sync_status, last_sync_error, created_at, updated_at,
    access_token, refresh_token, token_expires_at, sync_token";

type IntegrationRow = (Integration, String, String, Option<Instant>, Option<String>);

fn read_row(row: &Row) -> twb_core::rusqlite::Result<IntegrationRow> {
    let provider_text: String = row.get(2)?;
    let provider = Provider::parse(&provider_text).unwrap_or(Provider::Google);
    let settings_text: String = row.get(5)?;
    let access: Option<String> = row.get(12)?;
    let refresh: Option<String> = row.get(13)?;
    let integration = Integration {
        id: row.get(0)?,
        user_id: row.get(1)?,
        provider,
        calendar_id: row.get(3)?,
        calendar_name: row.get(4)?,
        sync_settings: SyncSettings::from_stored(provider, &settings_text),
        is_active: row.get(6)?,
        last_sync_at: row.get(7)?,
        last_sync_status: row.get(8)?,
        last_sync_error: row.get(9)?,
        has_credentials: access.as_deref().is_some_and(|t| !t.is_empty()),
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    };
    Ok((
        integration,
        access.unwrap_or_default(),
        refresh.unwrap_or_default(),
        row.get(14)?,
        row.get(15)?,
    ))
}

pub fn find(r: &Reader, id: i64) -> Result<Option<StoredIntegration>> {
    Ok(r.query_row(
        &format!("SELECT {COLS} FROM calendar_integrations WHERE id = ?1"),
        [id],
        read_row,
    )
    .optional()?
    .map(
        |(integration, sealed_access, sealed_refresh, token_expires_at, sync_token)| {
            StoredIntegration {
                integration,
                sealed_access,
                sealed_refresh,
                token_expires_at,
                sync_token,
            }
        },
    ))
}

/// The integration of this person; another person's row is "not found".
pub fn get_owned(r: &Reader, user: &User, id: i64) -> Result<StoredIntegration> {
    let found = find(r, id)?.ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    if found.integration.user_id != user.id {
        return Err(Error::not_found("Calendar integration not found"));
    }
    Ok(found)
}

pub fn find_by_provider(
    r: &Reader,
    user_id: i64,
    provider: Provider,
) -> Result<Option<StoredIntegration>> {
    let id: Option<i64> = r
        .query_row(
            "SELECT id FROM calendar_integrations WHERE user_id = ?1 AND provider = ?2 ORDER BY id LIMIT 1",
            params![user_id, provider.as_str()],
            |x| x.get(0),
        )
        .optional()?;
    match id {
        Some(id) => find(r, id),
        None => Ok(None),
    }
}

pub fn page(
    r: &Reader,
    user: &User,
    provider: Option<Provider>,
    query: &ListQuery,
) -> Result<Page<Integration>> {
    const SPEC: ListSpec = ListSpec {
        select: COLS,
        from: "calendar_integrations",
        sort: &[
            ("provider", "provider"),
            ("calendar_name", "calendar_name"),
            ("is_active", "is_active"),
            ("last_sync_at", "last_sync_at"),
            ("created_at", "created_at"),
        ],
        default_sort: "provider",
        search: &["provider", "calendar_name"],
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    filter.bind("user_id = ?", user.id);
    if let Some(provider) = provider {
        filter.bind("provider = ?", provider.as_str().to_owned());
    }
    list(r, user, &SPEC, query, filter, |row| {
        read_row(row).map(|(integration, _, _, _, _)| integration)
    })
}

pub fn list_for_user(r: &Reader, user_id: i64) -> Result<Vec<Integration>> {
    let mut q = r.prepare(&format!(
        "SELECT {COLS} FROM calendar_integrations WHERE user_id = ?1 ORDER BY provider, id"
    ))?;
    let rows = q.query_map([user_id], |row| read_row(row).map(|(i, _, _, _, _)| i))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Opens a sealed value. Text without the seal mark is returned as it is.
pub fn open_secret(r: &Reader, sealed: &str) -> Result<String> {
    if sealed.is_empty() {
        return Ok(String::new());
    }
    r.unseal(sealed)
}

fn safe_summary(integration: &Integration) -> Value {
    json!({
        "id": integration.id,
        "user_id": integration.user_id,
        "provider": integration.provider,
        "calendar_id": integration.calendar_id,
        "calendar_name": integration.calendar_name,
        "is_active": integration.is_active,
    })
}

/// What a connection keeps that is not in its settings.
#[derive(Default)]
pub struct Secrets {
    /// A plain token, a password or an access token. `None`: keep what is stored.
    pub access: Option<String>,
    /// A plain refresh token. `None`: keep what is stored.
    pub refresh: Option<String>,
    pub expires_at: Option<Instant>,
    /// Replace the tokens (new OAuth connection): clears an old refresh token when `refresh` is `None`.
    pub replace_tokens: bool,
    /// Drop the sync cursor: the next sync reads the whole window again.
    pub reset_sync: bool,
}

fn write_integration(
    tx: &Tx,
    existing: Option<&StoredIntegration>,
    user_id: i64,
    provider: Provider,
    settings: &SyncSettings,
    secrets: &Secrets,
    activate: Option<bool>,
) -> Result<Integration> {
    let now = tx.now();
    let settings_text = settings.to_text();
    let id = if let Some(old) = existing {
        let id = old.integration.id;
        let access = match &secrets.access {
            Some(value) => tx.seal(value)?,
            None => old.sealed_access.clone(),
        };
        let refresh = match (&secrets.refresh, secrets.replace_tokens) {
            (Some(value), _) => tx.seal(value)?,
            (None, true) => String::new(),
            (None, false) => old.sealed_refresh.clone(),
        };
        let expires = secrets.expires_at.or(if secrets.replace_tokens {
            None
        } else {
            old.token_expires_at
        });
        let active = activate.unwrap_or(old.integration.is_active);
        let sync_token =
            if secrets.reset_sync || old.integration.calendar_id != settings.calendar_id {
                None
            } else {
                old.sync_token.clone()
            };
        tx.execute(
            "UPDATE calendar_integrations SET provider = ?1, access_token = ?2, refresh_token = ?3,
                 token_expires_at = ?4, calendar_id = ?5, calendar_name = ?6, sync_settings = ?7,
                 is_active = ?8, updated_at = ?9, sync_token = ?10 WHERE id = ?11",
            params![
                provider.as_str(),
                access,
                refresh,
                expires,
                settings.calendar_id,
                settings.calendar_name,
                settings_text,
                active,
                now,
                sync_token,
                id
            ],
        )?;
        id
    } else {
        let access = match &secrets.access {
            Some(value) => tx.seal(value)?,
            None => String::new(),
        };
        let refresh = match &secrets.refresh {
            Some(value) => tx.seal(value)?,
            None => String::new(),
        };
        tx.execute(
            "INSERT INTO calendar_integrations (user_id, provider, access_token, refresh_token,
                 token_expires_at, calendar_id, calendar_name, sync_settings, is_active,
                 created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                user_id,
                provider.as_str(),
                access,
                refresh,
                secrets.expires_at,
                settings.calendar_id,
                settings.calendar_name,
                settings_text,
                activate.unwrap_or(true),
                now
            ],
        )?;
        tx.last_insert_rowid()
    };
    let saved = find(tx, id)?.ok_or_else(|| Error::internal("calendar integration vanished"))?;
    let after = safe_summary(&saved.integration);
    match existing {
        Some(old) => {
            tx.log(
                Change::updated("calendar_integration", id, provider.label())
                    .before(&safe_summary(&old.integration))
                    .after(&after),
            )?;
            tx.event_for(
                "calsync.integration.updated",
                json!({"id": id, "user_id": user_id, "provider": provider}),
                &Audience::new().user(user_id),
            )?;
        }
        None => {
            tx.log(Change::created("calendar_integration", id, provider.label()).after(&after))?;
            tx.event_for(
                "calsync.integration.created",
                json!({"id": id, "user_id": user_id, "provider": provider}),
                &Audience::new().user(user_id),
            )?;
        }
    }
    Ok(saved.integration)
}

/// Saves the settings and (when given) credentials of the connection of this provider for the person.
pub fn save_for_provider(
    tx: &Tx,
    user_id: i64,
    provider: Provider,
    settings: &SyncSettings,
    secrets: &Secrets,
    activate: Option<bool>,
) -> Result<Integration> {
    let existing = find_by_provider(tx, user_id, provider)?;
    write_integration(
        tx,
        existing.as_ref(),
        user_id,
        provider,
        settings,
        secrets,
        activate,
    )
}

pub fn update_by_id(
    tx: &Tx,
    user: &User,
    id: i64,
    settings: &SyncSettings,
    secrets: &Secrets,
    activate: Option<bool>,
) -> Result<Integration> {
    let existing = get_owned(tx, user, id)?;
    write_integration(
        tx,
        Some(&existing),
        user.id,
        existing.integration.provider,
        settings,
        secrets,
        activate,
    )
}

/// Keeps the certificate an administrator approved for this connection's server address.
pub fn trust_certificate(
    tx: &Tx,
    id: i64,
    fingerprint: &str,
    address: &str,
) -> Result<Integration> {
    let existing =
        find(tx, id)?.ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    let mut settings = existing.integration.sync_settings.clone();
    settings.trusted_cert_fingerprint = twb_core::http::normalize_fingerprint(fingerprint);
    settings.trusted_cert_address = Some(address.to_ascii_lowercase());
    write_integration(
        tx,
        Some(&existing),
        existing.integration.user_id,
        existing.integration.provider,
        &settings,
        &Secrets::default(),
        None,
    )
}

/// Saves the sync cursor of a connection (`None` clears it).
pub fn set_sync_token(tx: &Tx, id: i64, token: Option<&str>) -> Result<()> {
    tx.execute(
        "UPDATE calendar_integrations SET sync_token = ?1, updated_at = ?2 WHERE id = ?3",
        params![token, tx.now(), id],
    )?;
    Ok(())
}

/// The user took the permission away (or the refresh token expired): forget the tokens and switch
/// the connection off, so the screen asks to connect again.
pub fn revoke_tokens(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE calendar_integrations SET access_token = '', refresh_token = '', token_expires_at = NULL,
             sync_token = NULL, is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}

/// Deletes the connection and its sync history. Proposals and links go with it.
pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<Integration> {
    let existing = get_owned(tx, user, id)?;
    tx.execute(
        "DELETE FROM calendar_sync_events WHERE integration_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM calendar_integrations WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted(
            "calendar_integration",
            id,
            existing.integration.provider.label(),
        )
        .before(&safe_summary(&existing.integration)),
    )?;
    tx.event_for(
        "calsync.integration.deleted",
        json!({"id": id, "user_id": user.id, "provider": existing.integration.provider}),
        &Audience::new().user(user.id),
    )?;
    Ok(existing.integration)
}

// ---------------------------------------------------------------- sync events

#[derive(Debug, Clone, Serialize, TS)]
pub struct SyncEvent {
    pub id: i64,
    pub integration_id: i64,
    pub event_type: String,
    pub time_entry_id: Option<i64>,
    pub calendar_event_id: Option<String>,
    pub direction: String,
    pub status: String,
    pub error_message: Option<String>,
    pub created_at: Instant,
    pub synced_at: Option<Instant>,
}

const EVENT_COLS: &str = "id, integration_id, event_type, time_entry_id, calendar_event_id,
    direction, status, error_message, created_at, synced_at";

fn read_event(row: &Row) -> twb_core::rusqlite::Result<SyncEvent> {
    Ok(SyncEvent {
        id: row.get(0)?,
        integration_id: row.get(1)?,
        event_type: row.get(2)?,
        time_entry_id: row.get(3)?,
        calendar_event_id: row.get(4)?,
        direction: row.get(5)?,
        status: row.get(6)?,
        error_message: row.get(7)?,
        created_at: row.get(8)?,
        synced_at: row.get(9)?,
    })
}

pub fn recent_sync_events(r: &Reader, integration_id: i64, limit: i64) -> Result<Vec<SyncEvent>> {
    let mut q = r.prepare(&format!(
        "SELECT {EVENT_COLS} FROM calendar_sync_events WHERE integration_id = ?1 ORDER BY id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(params![integration_id, limit], read_event)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_sync_event(r: &Reader, id: i64) -> Result<Option<SyncEvent>> {
    Ok(r.query_row(
        &format!("SELECT {EVENT_COLS} FROM calendar_sync_events WHERE id = ?1"),
        [id],
        read_event,
    )
    .optional()?)
}

/// Everything one sync run did.
pub struct SyncRun<'a> {
    pub success: bool,
    pub direction: Direction,
    pub message: &'a str,
    pub imported: i64,
    pub proposed: i64,
    pub skipped: i64,
    pub exported: i64,
    pub errors: &'a [String],
}

/// Saves the result of one sync: the status on the connection and one row of `calendar_sync_events`.
pub fn finish_sync(
    tx: &Tx,
    integration_id: i64,
    user_id: i64,
    run: &SyncRun,
) -> Result<(Integration, SyncEvent)> {
    let now = tx.now();
    let status_text = if !run.success {
        "error"
    } else if run.errors.is_empty() {
        "success"
    } else {
        "partial"
    };
    let event_status = if !run.success {
        "failed"
    } else if run.errors.is_empty() {
        "synced"
    } else {
        "partial"
    };
    let error_text = if run.errors.is_empty() {
        None
    } else {
        Some(
            run.errors
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; "),
        )
    };
    tx.execute(
        "UPDATE calendar_integrations SET last_sync_at = ?1, last_sync_status = ?2,
             last_sync_error = ?3, updated_at = ?1 WHERE id = ?4",
        params![now, status_text, error_text, integration_id],
    )?;
    let direction = if run.direction == Direction::Export {
        "to_calendar"
    } else {
        "from_calendar"
    };
    tx.execute(
        "INSERT INTO calendar_sync_events (integration_id, event_type, time_entry_id, calendar_event_id,
             direction, status, error_message, created_at, synced_at)
         VALUES (?1, 'sync', NULL, NULL, ?2, ?3, ?4, ?5, ?5)",
        params![integration_id, direction, event_status, error_text, now],
    )?;
    let event_id = tx.last_insert_rowid();
    tx.event_for(
        "calsync.synced",
        json!({
            "id": integration_id,
            "user_id": user_id,
            "status": status_text,
            "imported": run.imported,
            "proposed": run.proposed,
            "skipped": run.skipped,
            "exported": run.exported,
            "message": run.message,
        }),
        &Audience::new().user(user_id),
    )?;
    let integration = find(tx, integration_id)?
        .ok_or_else(|| Error::not_found("Calendar integration not found"))?
        .integration;
    let event =
        find_sync_event(tx, event_id)?.ok_or_else(|| Error::internal("sync event vanished"))?;
    Ok((integration, event))
}

// ---------------------------------------------------------------- proposals

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ProposalStatus")]
pub enum ProposalStatus {
    Proposed,
    Accepted,
    Dismissed,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProposalStatus::Proposed => "proposed",
            ProposalStatus::Accepted => "accepted",
            ProposalStatus::Dismissed => "dismissed",
        }
    }

    pub fn parse(text: &str) -> Result<ProposalStatus> {
        Ok(match text {
            "proposed" => ProposalStatus::Proposed,
            "accepted" => ProposalStatus::Accepted,
            "dismissed" => ProposalStatus::Dismissed,
            _ => {
                return Err(Error::field(
                    "status",
                    "Choose proposed, accepted or dismissed.",
                ));
            }
        })
    }
}

impl ToSql for ProposalStatus {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for ProposalStatus {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        ProposalStatus::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Proposal {
    pub id: i64,
    pub integration_id: i64,
    pub user_id: i64,
    pub provider: Provider,
    pub calendar_name: Option<String>,
    pub external_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_time: Instant,
    pub end_time: Instant,
    pub duration_seconds: i64,
    pub all_day: bool,
    pub status: ProposalStatus,
    pub time_entry_id: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const PROPOSAL_SELECT: &str =
    "SELECT p.id, p.integration_id, p.user_id, p.provider, ci.calendar_name,
    p.external_id, p.title, p.description, p.location, p.start_time, p.end_time, p.all_day,
    p.status, p.time_entry_id, p.created_at, p.updated_at
    FROM calendar_proposals p LEFT JOIN calendar_integrations ci ON ci.id = p.integration_id";

fn read_proposal(row: &Row) -> twb_core::rusqlite::Result<Proposal> {
    let provider_text: String = row.get(3)?;
    let start: Instant = row.get(9)?;
    let end: Instant = row.get(10)?;
    Ok(Proposal {
        id: row.get(0)?,
        integration_id: row.get(1)?,
        user_id: row.get(2)?,
        provider: Provider::parse(&provider_text).unwrap_or(Provider::Google),
        calendar_name: row.get(4)?,
        external_id: row.get(5)?,
        title: row.get(6)?,
        description: row.get(7)?,
        location: row.get(8)?,
        start_time: start,
        end_time: end,
        duration_seconds: end.seconds_since(start).max(0),
        all_day: row.get(11)?,
        status: row.get(12)?,
        time_entry_id: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

pub fn find_proposal(r: &Reader, id: i64) -> Result<Option<Proposal>> {
    Ok(r.query_row(
        &format!("{PROPOSAL_SELECT} WHERE p.id = ?1"),
        [id],
        read_proposal,
    )
    .optional()?)
}

pub fn get_owned_proposal(r: &Reader, user: &User, id: i64) -> Result<Proposal> {
    let found =
        find_proposal(r, id)?.ok_or_else(|| Error::not_found("Proposed hours not found"))?;
    if found.user_id != user.id {
        return Err(Error::not_found("Proposed hours not found"));
    }
    Ok(found)
}

pub fn proposals_page(
    r: &Reader,
    user: &User,
    status: Option<ProposalStatus>,
    integration_id: Option<i64>,
    query: &ListQuery,
) -> Result<Page<Proposal>> {
    const SPEC: ListSpec = ListSpec {
        select: "p.id, p.integration_id, p.user_id, p.provider, ci.calendar_name, p.external_id,
            p.title, p.description, p.location, p.start_time, p.end_time, p.all_day, p.status,
            p.time_entry_id, p.created_at, p.updated_at",
        from: "calendar_proposals p LEFT JOIN calendar_integrations ci ON ci.id = p.integration_id",
        sort: &[
            ("start_time", "p.start_time"),
            ("title", "p.title"),
            ("status", "p.status"),
            ("created_at", "p.created_at"),
        ],
        default_sort: "-start_time",
        search: &["p.title", "p.description"],
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    filter.bind("p.user_id = ?", user.id);
    if let Some(status) = status {
        filter.bind("p.status = ?", status.as_str().to_owned());
    }
    if let Some(id) = integration_id {
        filter.bind("p.integration_id = ?", id);
    }
    list(r, user, &SPEC, query, filter, read_proposal)
}

/// One meeting found in a calendar.
#[derive(Debug, Clone)]
pub struct NewMeeting {
    pub external_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: Instant,
    pub end: Instant,
    pub all_day: bool,
}

pub struct SavedProposals {
    pub created: i64,
    pub skipped: i64,
    /// Pending proposals taken away because the meeting was deleted or cancelled.
    pub removed: i64,
}

fn marker_of(provider: Provider, external_id: &str) -> String {
    format!("[{}:{}]", provider.marker(), external_id)
}

fn remove_pending_proposal(tx: &Tx, integration_id: i64, external_id: &str) -> Result<i64> {
    let count = tx.execute(
        "DELETE FROM calendar_proposals WHERE integration_id = ?1 AND external_id = ?2 AND status = 'proposed'",
        params![integration_id, external_id],
    )?;
    Ok(count as i64)
}

/// Writes the meetings of one sync as proposals. A meeting never becomes a second proposal, and a meeting
/// that already became a time entry is never proposed again. `deleted_ids` are meetings the calendar
/// reported removed or cancelled; their pending proposal goes away (an accepted entry stays).
/// `full_window` is set when the answer covered the whole time window: a pending proposal in that
/// window whose meeting is not in `keep_ids` is gone.
#[allow(clippy::too_many_arguments)]
pub fn upsert_proposals(
    tx: &Tx,
    integration_id: i64,
    user_id: i64,
    provider: Provider,
    meetings: &[NewMeeting],
    deleted_ids: &[String],
    keep_ids: &std::collections::HashSet<String>,
    full_window: Option<(Instant, Instant)>,
) -> Result<SavedProposals> {
    let now = tx.now();
    let mut created = 0i64;
    let mut skipped = 0i64;
    let mut removed = 0i64;
    let mut handled: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for external_id in deleted_ids {
        if !handled.insert(external_id.as_str()) {
            continue;
        }
        removed += remove_pending_proposal(tx, integration_id, external_id)?;
    }
    if let Some((time_min, time_max)) = full_window {
        let mut q = tx.prepare(
            "SELECT id, external_id FROM calendar_proposals
             WHERE integration_id = ?1 AND status = 'proposed'
               AND start_time >= ?2 AND start_time <= ?3",
        )?;
        let rows = q.query_map(params![integration_id, time_min, time_max], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?))
        })?;
        let gone: Vec<i64> = rows
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, external_id)| {
                !keep_ids.contains(external_id) && !handled.contains(external_id.as_str())
            })
            .map(|(id, _)| id)
            .collect();
        for id in gone {
            tx.execute("DELETE FROM calendar_proposals WHERE id = ?1", [id])?;
            removed += 1;
        }
    }
    for m in meetings {
        if m.all_day || m.end <= m.start || m.external_id.trim().is_empty() {
            skipped += 1;
            continue;
        }
        let existing: Option<(i64, ProposalStatus)> = tx
            .query_row(
                "SELECT id, status FROM calendar_proposals WHERE integration_id = ?1 AND external_id = ?2",
                params![integration_id, &m.external_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        if let Some((id, status)) = existing {
            if status == ProposalStatus::Proposed {
                tx.execute(
                    "UPDATE calendar_proposals SET title = ?1, description = ?2, location = ?3,
                         start_time = ?4, end_time = ?5, updated_at = ?6 WHERE id = ?7",
                    params![m.title, m.description, m.location, m.start, m.end, now, id],
                )?;
            }
            skipped += 1;
            continue;
        }
        let marker = marker_of(provider, &m.external_id);
        let already_entry: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM time_entries WHERE user_id = ?1 AND instr(coalesce(notes, ''), ?2) > 0)",
            params![user_id, &marker],
            |x| x.get(0),
        )?;
        if already_entry {
            skipped += 1;
            continue;
        }
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO calendar_proposals (integration_id, user_id, provider, external_id,
                 title, description, location, start_time, end_time, all_day, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 'proposed', ?10, ?10)",
            params![
                integration_id,
                user_id,
                provider.as_str(),
                &m.external_id,
                m.title,
                m.description,
                m.location,
                m.start,
                m.end,
                now
            ],
        )?;
        if inserted > 0 {
            let id = tx.last_insert_rowid();
            created += 1;
            tx.event_for(
                "calsync.proposal.created",
                json!({"id": id, "user_id": user_id}),
                &Audience::new().user(user_id),
            )?;
        } else {
            skipped += 1;
        }
    }
    Ok(SavedProposals {
        created,
        skipped,
        removed,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AcceptedProposal {
    pub proposal: Proposal,
    pub time_entry_id: i64,
}

fn project_allowed(
    tx: &Tx,
    _user: &User,
    project_id: Option<i64>,
    explicit: bool,
) -> Result<Option<i64>> {
    let Some(id) = project_id else {
        return Ok(None);
    };
    let status: Option<String> = tx
        .query_row("SELECT status FROM projects WHERE id = ?1", [id], |x| {
            x.get(0)
        })
        .optional()?;
    match status {
        None => {
            if explicit {
                Err(Error::field(
                    "project_id",
                    "Selected project not found or is not active.",
                ))
            } else {
                Ok(None)
            }
        }
        Some(status) if explicit || status == "active" => Ok(Some(id)),
        Some(_) => Ok(None),
    }
}

fn accept_one(
    tx: &Tx,
    user: &User,
    proposal: &Proposal,
    explicit_project: Option<i64>,
) -> Result<AcceptedProposal> {
    match proposal.status {
        ProposalStatus::Accepted => {
            return Err(Error {
                code: "already_accepted",
                ..Error::conflict("This meeting already became a time entry.")
            }
            .with("time_entry_id", proposal.time_entry_id.unwrap_or(0)));
        }
        ProposalStatus::Dismissed => {
            return Err(Error {
                code: "dismissed",
                ..Error::conflict("This meeting was dismissed and cannot become a time entry.")
            });
        }
        ProposalStatus::Proposed => {}
    }
    let integration = find(tx, proposal.integration_id)?
        .ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    let project_id = match explicit_project {
        Some(id) => project_allowed(tx, user, Some(id), true)?,
        None => project_allowed(
            tx,
            user,
            integration.integration.sync_settings.default_project_id,
            false,
        )?,
    };
    let Some(project_id) = project_id else {
        return Err(Error::field(
            "project_id",
            "Choose a project for this meeting, or set a default project on the calendar connection.",
        ));
    };
    let now = tx.now();
    let duration = proposal.end_time.seconds_since(proposal.start_time);
    if duration <= 0 {
        return Err(Error::conflict("This meeting has no length."));
    }
    let notes = format!(
        "{} {}",
        proposal.title,
        marker_of(proposal.provider, &proposal.external_id)
    );
    // The one public way into `time_entries`: it applies the rounding, the lock and the price snapshot of
    // the time area (and logs the entry itself).
    let mut entry = twb_time::store::NewEntry::new(proposal.start_time);
    entry.project_id = Some(project_id);
    entry.end_time = Some(proposal.end_time);
    entry.duration_seconds = Some(duration);
    entry.notes = Some(notes);
    entry.source = "auto".to_owned();
    entry.billable = Some(false);
    entry.skip_requirements = true;
    entry.skip_overlap = true;
    let saved = twb_time::store::save_entry(tx, user, entry)?;
    let entry_id = saved.id;
    let changed = tx.execute(
        "UPDATE calendar_proposals SET status = 'accepted', time_entry_id = ?1, updated_at = ?2
         WHERE id = ?3 AND status = 'proposed'",
        params![entry_id, now, proposal.id],
    )?;
    if changed != 1 {
        return Err(Error {
            code: "already_accepted",
            ..Error::conflict("This meeting already became a time entry.")
        });
    }
    tx.execute(
        "INSERT INTO calendar_sync_events (integration_id, event_type, time_entry_id, calendar_event_id,
             direction, status, error_message, created_at, synced_at)
         VALUES (?1, 'time_entry_created', ?2, ?3, 'from_calendar', 'synced', NULL, ?4, ?4)",
        params![
            proposal.integration_id,
            entry_id,
            &proposal.external_id,
            now
        ],
    )?;
    let updated =
        find_proposal(tx, proposal.id)?.ok_or_else(|| Error::internal("proposal vanished"))?;
    tx.log(
        Change::updated("calendar_proposal", proposal.id, &proposal.title)
            .before(proposal)
            .after(&updated),
    )?;
    tx.event_for(
        "calsync.proposal.accepted",
        json!({
            "id": proposal.id,
            "user_id": user.id,
            "time_entry_id": entry_id,
        }),
        &Audience::new().user(user.id),
    )?;
    Ok(AcceptedProposal {
        proposal: updated,
        time_entry_id: entry_id,
    })
}

pub fn accept_proposal(
    tx: &Tx,
    user: &User,
    id: i64,
    project_id: Option<i64>,
) -> Result<AcceptedProposal> {
    let proposal = get_owned_proposal(tx, user, id)?;
    accept_one(tx, user, &proposal, project_id)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct AcceptAllResult {
    pub accepted: i64,
    pub time_entry_ids: Vec<i64>,
    pub integration_id: Option<i64>,
}

/// Accepts every proposed meeting of this person. A meeting that was accepted in the meantime is left alone.
/// With `integration_id`, only the meetings of that calendar connection are accepted.
pub fn accept_all(
    tx: &Tx,
    user: &User,
    project_id: Option<i64>,
    integration_id: Option<i64>,
) -> Result<AcceptAllResult> {
    if let Some(id) = project_id {
        project_allowed(tx, user, Some(id), true)?;
    }
    let mut q = tx.prepare(
        "SELECT id FROM calendar_proposals
         WHERE user_id = ?1 AND status = 'proposed' AND (?2 IS NULL OR integration_id = ?2)
         ORDER BY start_time, id",
    )?;
    let rows = q.query_map(params![user.id, integration_id], |x| x.get(0))?;
    let ids: Vec<i64> = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = AcceptAllResult {
        accepted: 0,
        time_entry_ids: Vec::new(),
        integration_id,
    };
    for id in ids {
        let Some(proposal) = find_proposal(tx, id)? else {
            continue;
        };
        if proposal.status != ProposalStatus::Proposed {
            continue;
        }
        match accept_one(tx, user, &proposal, project_id) {
            Ok(done) => {
                out.accepted += 1;
                out.time_entry_ids.push(done.time_entry_id);
            }
            Err(e) if e.code == "already_accepted" => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

pub fn dismiss_proposal(tx: &Tx, user: &User, id: i64) -> Result<Proposal> {
    let proposal = get_owned_proposal(tx, user, id)?;
    match proposal.status {
        ProposalStatus::Accepted => {
            return Err(Error {
                code: "already_accepted",
                ..Error::conflict("This meeting already became a time entry.")
            });
        }
        ProposalStatus::Dismissed => return Ok(proposal),
        ProposalStatus::Proposed => {}
    }
    let now = tx.now();
    tx.execute(
        "UPDATE calendar_proposals SET status = 'dismissed', updated_at = ?1 WHERE id = ?2 AND status = 'proposed'",
        params![now, id],
    )?;
    let updated = find_proposal(tx, id)?.ok_or_else(|| Error::internal("proposal vanished"))?;
    tx.log(
        Change::updated("calendar_proposal", id, &proposal.title)
            .before(&proposal)
            .after(&updated),
    )?;
    tx.event_for(
        "calsync.proposal.dismissed",
        json!({"id": id, "user_id": user.id}),
        &Audience::new().user(user.id),
    )?;
    Ok(updated)
}

// ---------------------------------------------------------------- links

#[derive(Debug, Clone)]
pub struct Link {
    pub id: i64,
    pub integration_id: i64,
    pub kind: String,
    pub local_id: i64,
    pub external_id: String,
    pub external_href: Option<String>,
}

pub fn link_for(
    r: &Reader,
    integration_id: i64,
    kind: &str,
    local_id: i64,
) -> Result<Option<Link>> {
    Ok(r.query_row(
        "SELECT id, integration_id, kind, local_id, external_id, external_href
         FROM calendar_event_links WHERE integration_id = ?1 AND kind = ?2 AND local_id = ?3",
        params![integration_id, kind, local_id],
        |row| {
            Ok(Link {
                id: row.get(0)?,
                integration_id: row.get(1)?,
                kind: row.get(2)?,
                local_id: row.get(3)?,
                external_id: row.get(4)?,
                external_href: row.get(5)?,
            })
        },
    )
    .optional()?)
}

pub fn links_of_kind(r: &Reader, integration_id: i64, kind: &str) -> Result<Vec<Link>> {
    let mut q = r.prepare(
        "SELECT id, integration_id, kind, local_id, external_id, external_href
         FROM calendar_event_links WHERE integration_id = ?1 AND kind = ?2 ORDER BY id",
    )?;
    let rows = q.query_map(params![integration_id, kind], |row| {
        Ok(Link {
            id: row.get(0)?,
            integration_id: row.get(1)?,
            kind: row.get(2)?,
            local_id: row.get(3)?,
            external_id: row.get(4)?,
            external_href: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn set_link(
    tx: &Tx,
    integration_id: i64,
    kind: &str,
    local_id: i64,
    external_id: &str,
    external_href: Option<&str>,
) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO calendar_event_links (integration_id, kind, local_id, external_id, external_href,
             created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT (integration_id, kind, local_id) DO UPDATE SET
             external_id = excluded.external_id, external_href = excluded.external_href,
             updated_at = excluded.updated_at",
        params![
            integration_id,
            kind,
            local_id,
            external_id,
            external_href,
            now
        ],
    )?;
    Ok(())
}

pub fn remove_link(tx: &Tx, id: i64) -> Result<()> {
    tx.execute("DELETE FROM calendar_event_links WHERE id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- OAuth states

const OAUTH_STATE_SECONDS: i64 = 600;

pub fn new_oauth_state(
    tx: &Tx,
    user_id: i64,
    provider: Provider,
    state: &str,
    code_verifier: Option<&str>,
) -> Result<()> {
    let now = tx.now();
    let expires = now.add_seconds(OAUTH_STATE_SECONDS);
    tx.execute(
        "DELETE FROM calendar_oauth_states WHERE expires_at < ?1",
        params![now],
    )?;
    tx.execute(
        "INSERT INTO calendar_oauth_states (state, user_id, provider, expires_at, created_at, code_verifier)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![state, user_id, provider.as_str(), expires, now, code_verifier],
    )?;
    Ok(())
}

/// The state of an OAuth callback that was valid: it gave the PKCE verifier, when one was saved.
pub struct OAuthState {
    pub code_verifier: Option<String>,
}

/// Checks the state of an OAuth callback and takes it (one try only).
pub fn take_oauth_state(
    tx: &Tx,
    user_id: i64,
    provider: Provider,
    state: &str,
) -> Result<Option<OAuthState>> {
    let now = tx.now();
    let row: Option<(i64, String, Instant, Option<String>)> = tx
        .query_row(
            "SELECT user_id, provider, expires_at, code_verifier FROM calendar_oauth_states WHERE state = ?1",
            [state],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )
        .optional()?;
    let Some((owner, stored_provider, expires, code_verifier)) = row else {
        return Ok(None);
    };
    tx.execute(
        "DELETE FROM calendar_oauth_states WHERE state = ?1",
        [state],
    )?;
    if owner == user_id && stored_provider == provider.as_str() && expires > now {
        Ok(Some(OAuthState { code_verifier }))
    } else {
        Ok(None)
    }
}

pub fn sync_due(r: &Reader, now: Instant) -> Result<Vec<i64>> {
    let mut q = r.prepare(
        "SELECT id, provider, sync_settings, last_sync_at FROM calendar_integrations WHERE is_active = 1 ORDER BY id",
    )?;
    let rows = q.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<Instant>>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, provider_text, text, last) = row?;
        let provider = Provider::parse(&provider_text).unwrap_or(Provider::Google);
        let settings = SyncSettings::from_stored(provider, &text);
        if !settings.auto_sync {
            continue;
        }
        let interval = settings.sync_interval.max(1) * 60;
        if last.is_none_or(|l| now.seconds_since(l) >= interval) {
            out.push(id);
        }
    }
    Ok(out)
}
