//! Sync of one calendar connection: meetings become proposed hours, time entries and approved leave go
//! to the calendar.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::params;
use twb_core::{App, Error, Instant, Result};

use crate::ical;
use crate::{caldav, google, ics, net, outlook, rules, store};

#[derive(Debug, Clone, Serialize, TS)]
pub struct TestCalendar {
    pub id: String,
    pub name: String,
    pub primary: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TestResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub calendars: Option<Vec<TestCalendar>>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SyncResult {
    pub success: bool,
    pub ok: bool,
    pub message: String,
    pub integration_id: i64,
    pub sync_event_id: i64,
    pub time_entry_id: Option<i64>,
    pub sync_event: store::SyncEvent,
    pub imported: i64,
    pub proposed: i64,
    pub skipped: i64,
    pub exported: i64,
    pub errors: Vec<String>,
}

fn not_configured(message: &str) -> Error {
    Error::new(StatusCode::BAD_REQUEST, "not_configured", message)
}

pub(crate) async fn google_creds(app: &App) -> Result<(String, String)> {
    app.read(|r| {
        let id: String = r.setting("google_calendar_client_id")?;
        let secret = r.secret_setting("google_calendar_client_secret")?;
        Ok((id.trim().to_owned(), secret))
    })
    .await
}

pub(crate) async fn outlook_creds(app: &App) -> Result<(String, String, String)> {
    app.read(|r| {
        let id: String = r.setting("outlook_calendar_client_id")?;
        let secret = r.secret_setting("outlook_calendar_client_secret")?;
        let tenant: String = r.setting("outlook_calendar_tenant_id")?;
        Ok((id.trim().to_owned(), secret, outlook::tenant(&tenant)))
    })
    .await
}

async fn open_tokens(app: &App, stored: &store::StoredIntegration) -> Result<(String, String)> {
    let sealed_access = stored.sealed_access.clone();
    let sealed_refresh = stored.sealed_refresh.clone();
    app.read(move |r| {
        Ok((
            store::open_secret(r, &sealed_access)?,
            store::open_secret(r, &sealed_refresh)?,
        ))
    })
    .await
}

/// The access token of Google, renewed when it is about to run out (as `_refresh_token_if_needed`).
/// With `force`, the token is renewed even when it does not look expired (after an HTTP 401).
pub(crate) async fn google_access(app: &App, stored: &store::StoredIntegration) -> Result<String> {
    google_access_with(app, stored, false).await
}

pub(crate) async fn google_access_fresh(
    app: &App,
    stored: &store::StoredIntegration,
) -> Result<String> {
    google_access_with(app, stored, true).await
}

async fn google_access_with(
    app: &App,
    stored: &store::StoredIntegration,
    force: bool,
) -> Result<String> {
    let (access, refresh) = open_tokens(app, stored).await?;
    let now = app.now();
    if !force
        && !access.is_empty()
        && stored
            .token_expires_at
            .is_some_and(|e| e > now.add_seconds(300))
    {
        return Ok(access);
    }
    if refresh.is_empty() {
        if !force && !access.is_empty() {
            return Ok(access);
        }
        return Err(not_configured(
            "No Google credentials stored. Connect Google Calendar again.",
        ));
    }
    let (client_id, client_secret) = google_creds(app).await?;
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(not_configured(
            "Google Calendar OAuth credentials are not configured. Ask an administrator to add them in the settings.",
        ));
    }
    let (new_access, new_refresh, expires) =
        match google::refresh(app, &client_id, &client_secret, &refresh).await {
            Ok(value) => value,
            Err(e) if e.code == "revoked" => {
                let id = stored.integration.id;
                let message = e.message.clone();
                app.write(move |tx| store::revoke_tokens(tx, id)).await?;
                return Err(Error::new(StatusCode::BAD_GATEWAY, "revoked", message));
            }
            Err(e) => return Err(e),
        };
    let id = stored.integration.id;
    let sealed_access = new_access.clone();
    app.write(move |tx| {
        let sealed = tx.seal(&sealed_access)?;
        let sealed_refresh = match &new_refresh {
            Some(token) => Some(tx.seal(token)?),
            None => None,
        };
        tx.execute(
            "UPDATE calendar_integrations SET access_token = ?1,
                 refresh_token = coalesce(?2, refresh_token), token_expires_at = ?3, updated_at = ?4
             WHERE id = ?5",
            params![sealed, sealed_refresh, expires, tx.now(), id],
        )?;
        Ok(())
    })
    .await?;
    Ok(new_access)
}

/// The access token of Microsoft Graph for Outlook Calendar.
pub(crate) async fn outlook_access(app: &App, stored: &store::StoredIntegration) -> Result<String> {
    outlook_access_with(app, stored, false).await
}

pub(crate) async fn outlook_access_fresh(
    app: &App,
    stored: &store::StoredIntegration,
) -> Result<String> {
    outlook_access_with(app, stored, true).await
}

async fn outlook_access_with(
    app: &App,
    stored: &store::StoredIntegration,
    force: bool,
) -> Result<String> {
    let (access, refresh) = open_tokens(app, stored).await?;
    let now = app.now();
    if !force
        && !access.is_empty()
        && stored
            .token_expires_at
            .is_some_and(|e| e > now.add_seconds(300))
    {
        return Ok(access);
    }
    if refresh.is_empty() {
        if !force && !access.is_empty() {
            return Ok(access);
        }
        return Err(not_configured(
            "No Outlook credentials stored. Connect Outlook Calendar again.",
        ));
    }
    let (client_id, client_secret, tenant) = outlook_creds(app).await?;
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(not_configured(
            "Outlook Calendar OAuth credentials are not configured. Ask an administrator to add them in the settings.",
        ));
    }
    let (new_access, new_refresh, expires) =
        match outlook::refresh(app, &client_id, &client_secret, &tenant, &refresh).await {
            Ok(value) => value,
            Err(e) if e.code == "revoked" => {
                let id = stored.integration.id;
                let message = e.message.clone();
                app.write(move |tx| store::revoke_tokens(tx, id)).await?;
                return Err(Error::new(StatusCode::BAD_GATEWAY, "revoked", message));
            }
            Err(e) => return Err(e),
        };
    let id = stored.integration.id;
    let access_to_store = new_access.clone();
    app.write(move |tx| {
        let sealed = tx.seal(&access_to_store)?;
        let sealed_refresh = match &new_refresh {
            Some(token) => Some(tx.seal(token)?),
            None => None,
        };
        tx.execute(
            "UPDATE calendar_integrations SET access_token = ?1,
                 refresh_token = coalesce(?2, refresh_token), token_expires_at = ?3, updated_at = ?4
             WHERE id = ?5",
            params![sealed, sealed_refresh, expires, tx.now(), id],
        )?;
        Ok(())
    })
    .await?;
    Ok(new_access)
}

async fn failure_message(app: &App, integration_id: i64, message: String) -> Result<SyncResult> {
    let stored = app
        .read(move |r| store::find(r, integration_id))
        .await?
        .ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    let user_id = stored.integration.user_id;
    let direction = stored.integration.sync_settings.direction();
    let errors = vec![message.clone()];
    let text = message.clone();
    let (_, event) = app
        .write(move |tx| {
            store::finish_sync(
                tx,
                integration_id,
                user_id,
                &store::SyncRun {
                    success: false,
                    direction,
                    message: &text,
                    imported: 0,
                    proposed: 0,
                    skipped: 0,
                    exported: 0,
                    errors: &errors,
                },
            )
        })
        .await?;
    Ok(SyncResult {
        success: false,
        ok: false,
        message: message.clone(),
        integration_id,
        sync_event_id: event.id,
        time_entry_id: None,
        sync_event: event,
        imported: 0,
        proposed: 0,
        skipped: 0,
        exported: 0,
        errors: vec![message],
    })
}

fn has_import_marker(notes: Option<&str>) -> bool {
    notes.is_some_and(|n| {
        ["[gcal:", "[outlook:", "[caldav:", "[ics:"]
            .iter()
            .any(|marker| n.contains(marker))
    })
}

fn is_own_event(fetched: &net::FetchedEvent) -> bool {
    fetched.title.contains(google::TT_MARKER)
        || fetched
            .description
            .as_deref()
            .is_some_and(|d| d.trim_start().starts_with("Time Will Bill:"))
}

struct Outgoing {
    events: Vec<net::OutboundEvent>,
    approved_leave_ids: HashSet<i64>,
}

fn build_outgoing(
    r: &twb_core::Reader,
    user_id: i64,
    time_min: Instant,
    time_max: Instant,
) -> Result<Outgoing> {
    let now = r.now();
    let zone = r.office_zone()?;
    let mut events = Vec::new();

    // Time entries of this person in the window.
    {
        let mut q = r.prepare(
            "SELECT t.id, t.notes, t.tags, t.start_time, t.end_time, p.name, k.name, t.billable,
                    t.created_at, t.updated_at
             FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
                 LEFT JOIN tasks k ON k.id = t.task_id
             WHERE t.user_id = ?1 AND t.end_time IS NOT NULL AND t.start_time >= ?2 AND t.start_time <= ?3
             ORDER BY t.start_time, t.id",
        )?;
        let rows = q.query_map(params![user_id, time_min, time_max], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Instant>(3)?,
                row.get::<_, Instant>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, bool>(7)?,
                row.get::<_, Instant>(8)?,
                row.get::<_, Instant>(9)?,
            ))
        })?;
        for row in rows {
            let (id, notes, tags, start, end, project, task, billable, created, updated) = row?;
            if has_import_marker(notes.as_deref()) {
                continue;
            }
            let parts: Vec<&str> = [project.as_deref(), task.as_deref()]
                .into_iter()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .collect();
            let title = if parts.is_empty() {
                "Time Entry".to_owned()
            } else {
                parts.join(" - ")
            };
            let mut description = "Time Will Bill: Created from time entry".to_owned();
            if let Some(text) = notes.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                description.push_str("\n\n");
                description.push_str(text);
            }
            if let Some(text) = tags.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                description.push_str("\n\nTags: ");
                description.push_str(text);
            }
            events.push(net::OutboundEvent {
                kind: "time_entry",
                local_id: id,
                uid: format!("timetracker-{id}@timetracker.local"),
                title,
                description,
                start,
                end,
                all_day: None,
                billable: Some(billable),
                created: created.max(start),
                updated: updated.max(start),
            });
        }
    }

    // Approved leave of this person in the window.
    let approved_leave_ids: HashSet<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM time_off_requests WHERE user_id = ?1 AND status = 'approved'",
        )?;
        let rows = q.query_map([user_id], |row| row.get::<_, i64>(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    {
        let date_min = time_min.date_in(zone);
        let date_max = time_max.date_in(zone);
        let mut q = r.prepare(
            "SELECT r.id, r.start_date, r.end_date, lt.name
             FROM time_off_requests r JOIN leave_types lt ON lt.id = r.leave_type_id
             WHERE r.user_id = ?1 AND r.status = 'approved' AND r.end_date >= ?2 AND r.start_date <= ?3
             ORDER BY r.start_date, r.id",
        )?;
        let rows = q.query_map(params![user_id, date_min, date_max], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, twb_core::Date>(1)?,
                row.get::<_, twb_core::Date>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (id, start_date, end_date, leave_type) = row?;
            let end_exclusive = end_date.add_days(1);
            let start = net::date_start_utc(start_date).unwrap_or(time_min);
            let end = net::date_start_utc(end_exclusive).unwrap_or(time_max);
            events.push(net::OutboundEvent {
                kind: "leave",
                local_id: id,
                uid: format!("timetracker-leave-{id}@timetracker.local"),
                title: format!("Time off: {leave_type}"),
                description: "Time Will Bill: Approved leave".to_owned(),
                start,
                end,
                all_day: Some((start_date, end_exclusive)),
                billable: None,
                created: now,
                updated: now,
            });
        }
    }

    // Calendar events of this person in the window (the old screens kept these in `calendar_events`).
    {
        let mut q = r.prepare(
            "SELECT id, title, description, location, event_type, start_time, end_time, all_day,
                    created_at, updated_at
             FROM calendar_events
             WHERE user_id = ?1 AND start_time >= ?2 AND start_time <= ?3
                 AND coalesce(description, '') NOT LIKE '%[CalDAV:%'
                 AND coalesce(description, '') NOT LIKE '%[Google Calendar:%'
             ORDER BY start_time, id",
        )?;
        let rows = q.query_map(params![user_id, time_min, time_max], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Instant>(5)?,
                row.get::<_, Instant>(6)?,
                row.get::<_, bool>(7)?,
                row.get::<_, Instant>(8)?,
                row.get::<_, Instant>(9)?,
            ))
        })?;
        for row in rows {
            let (
                id,
                title,
                description,
                location,
                event_type,
                start,
                end,
                all_day,
                created,
                updated,
            ) = row?;
            let mut parts = vec![format!(
                "Time Will Bill: Created from calendar event [CalendarEvent: {id}]"
            )];
            if let Some(text) = description
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                parts.push(text.to_owned());
            }
            if let Some(text) = location.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                parts.push(format!("Location: {text}"));
            }
            if !event_type.trim().is_empty() {
                parts.push(format!("Type: {event_type}"));
            }
            let all_day_range = if all_day {
                let first = start.date_in(zone);
                let last = end.date_in(zone);
                let exclusive = if last > first {
                    last.add_days(1)
                } else {
                    first.add_days(1)
                };
                Some((first, exclusive))
            } else {
                None
            };
            events.push(net::OutboundEvent {
                kind: "calendar_event",
                local_id: id,
                uid: format!("timetracker-calendarevent-{id}@timetracker.local"),
                title: if title.trim().is_empty() {
                    "Calendar Event".to_owned()
                } else {
                    title
                },
                description: parts.join("\n\n"),
                start,
                end,
                all_day: all_day_range,
                billable: None,
                created: created.max(start),
                updated: updated.max(start),
            });
        }
    }

    Ok(Outgoing {
        events,
        approved_leave_ids,
    })
}

enum LinkChange {
    Set {
        kind: &'static str,
        local_id: i64,
        external_id: String,
        external_href: Option<String>,
    },
    Remove {
        id: i64,
    },
}

fn link_map(links: &[store::Link]) -> HashMap<(String, i64), &store::Link> {
    links
        .iter()
        .map(|l| ((l.kind.clone(), l.local_id), l))
        .collect()
}

async fn read_links(app: &App, integration_id: i64) -> Result<Vec<store::Link>> {
    app.read(move |r| {
        let mut all = store::links_of_kind(r, integration_id, "time_entry")?;
        all.extend(store::links_of_kind(r, integration_id, "leave")?);
        all.extend(store::links_of_kind(r, integration_id, "calendar_event")?);
        Ok(all)
    })
    .await
}

async fn export_caldav(
    app: &App,
    creds: &caldav::Creds,
    calendar_url: &str,
    outgoing: &Outgoing,
    links: &[store::Link],
) -> Result<(i64, Vec<String>, Vec<LinkChange>)> {
    let map = link_map(links);
    let mut exported = 0i64;
    let mut errors = Vec::new();
    let mut changes = Vec::new();
    let base = caldav::ensure_trailing_slash(calendar_url);
    for event in &outgoing.events {
        let content = ical::generate_ical_event(
            &event.uid,
            &event.title,
            &event.description,
            event.start,
            event.end,
            event.created,
            event.updated,
            event.all_day,
        );
        let link = map.get(&(event.kind.to_owned(), event.local_id)).copied();
        let stored_href = link.and_then(|l| l.external_href.as_deref());
        match caldav::create_or_update_event(
            app,
            creds,
            calendar_url,
            &event.uid,
            &content,
            stored_href,
        )
        .await
        {
            Ok(true) => {
                exported += 1;
                let href = stored_href
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{base}{}.ics", event.uid));
                changes.push(LinkChange::Set {
                    kind: event.kind,
                    local_id: event.local_id,
                    external_id: event.uid.clone(),
                    external_href: Some(href),
                });
            }
            Ok(false) => errors.push(format!("Failed to sync {} to the calendar.", event.title)),
            Err(e) => errors.push(format!("{}: {}", event.title, e.message)),
        }
    }
    for link in links.iter().filter(|l| l.kind == "leave") {
        if outgoing.approved_leave_ids.contains(&link.local_id) {
            continue;
        }
        match caldav::delete_event(
            app,
            creds,
            calendar_url,
            &link.external_id,
            link.external_href.as_deref(),
        )
        .await
        {
            Ok(_) => changes.push(LinkChange::Remove { id: link.id }),
            Err(e) => errors.push(format!(
                "Could not remove leave from the calendar: {}",
                e.message
            )),
        }
    }
    Ok((exported, errors, changes))
}

async fn export_google(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    outgoing: &Outgoing,
    links: &[store::Link],
) -> (i64, Vec<String>, Vec<LinkChange>) {
    let map = link_map(links);
    let mut exported = 0i64;
    let mut errors = Vec::new();
    let mut changes = Vec::new();
    for event in &outgoing.events {
        let link = map.get(&(event.kind.to_owned(), event.local_id)).copied();
        let result = match link {
            Some(link) => {
                google::update_event(app, access_token, calendar_id, &link.external_id, event)
                    .await
                    .map(|()| None)
            }
            None => google::create_event(app, access_token, calendar_id, event)
                .await
                .map(Some),
        };
        match result {
            Ok(created) => {
                exported += 1;
                if let Some(id) = created {
                    changes.push(LinkChange::Set {
                        kind: event.kind,
                        local_id: event.local_id,
                        external_id: id,
                        external_href: None,
                    });
                }
            }
            Err(e) => errors.push(format!("{}: {}", event.title, e.message)),
        }
    }
    for link in links.iter().filter(|l| l.kind == "leave") {
        if outgoing.approved_leave_ids.contains(&link.local_id) {
            continue;
        }
        match google::delete_event(app, access_token, calendar_id, &link.external_id).await {
            Ok(()) => changes.push(LinkChange::Remove { id: link.id }),
            Err(e) => errors.push(format!(
                "Could not remove leave from Google Calendar: {}",
                e.message
            )),
        }
    }
    (exported, errors, changes)
}

async fn export_outlook(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    outgoing: &Outgoing,
    links: &[store::Link],
) -> (i64, Vec<String>, Vec<LinkChange>) {
    let map = link_map(links);
    let mut exported = 0i64;
    let mut errors = Vec::new();
    let mut changes = Vec::new();
    for event in &outgoing.events {
        let link = map.get(&(event.kind.to_owned(), event.local_id)).copied();
        let result = match link {
            Some(link) => {
                outlook::update_event(app, access_token, calendar_id, &link.external_id, event)
                    .await
                    .map(|()| None)
            }
            None => outlook::create_event(app, access_token, calendar_id, event)
                .await
                .map(Some),
        };
        match result {
            Ok(created) => {
                exported += 1;
                if let Some(id) = created {
                    changes.push(LinkChange::Set {
                        kind: event.kind,
                        local_id: event.local_id,
                        external_id: id,
                        external_href: None,
                    });
                }
            }
            Err(e) => errors.push(format!("{}: {}", event.title, e.message)),
        }
    }
    for link in links.iter().filter(|l| l.kind == "leave") {
        if outgoing.approved_leave_ids.contains(&link.local_id) {
            continue;
        }
        match outlook::delete_event(app, access_token, calendar_id, &link.external_id).await {
            Ok(()) => changes.push(LinkChange::Remove { id: link.id }),
            Err(e) => errors.push(format!(
                "Could not remove leave from Outlook Calendar: {}",
                e.message
            )),
        }
    }
    (exported, errors, changes)
}

fn summary_message(proposed: i64, skipped: i64, exported: i64, errors: &[String]) -> String {
    if errors.is_empty() {
        format!(
            "Sync completed. {proposed} proposed hours, {skipped} skipped, {exported} exported."
        )
    } else {
        format!(
            "Sync finished with {} errors. {proposed} proposed hours, {skipped} skipped, {exported} exported.",
            errors.len()
        )
    }
}

/// Runs one full sync of a connection and records its result.
pub async fn sync_integration(app: &App, integration_id: i64) -> Result<SyncResult> {
    let stored = app
        .read(move |r| store::find(r, integration_id))
        .await?
        .ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    let integration = stored.integration.clone();
    let provider = integration.provider;
    let user_id = integration.user_id;
    let settings = integration.sync_settings.clone();
    let direction = settings.direction();

    if !integration.is_active {
        return failure_message(
            app,
            integration_id,
            "This calendar connection is off. Turn it on first.".to_owned(),
        )
        .await;
    }

    let now = app.now();
    let time_min = now.add_seconds(-settings.lookback_days.max(0) * 86400);
    let time_max = now.add_seconds(settings.lookahead_days.max(0) * 86400);

    let identity = settings.email.clone().or_else(|| settings.username.clone());
    let mut fetch = net::FetchResult::default();
    let mut exported = 0i64;
    let mut export_errors: Vec<String> = Vec::new();
    let mut link_changes: Vec<LinkChange> = Vec::new();

    match provider {
        rules::Provider::IcsFile => {
            let Some(path) = settings.file_path.clone() else {
                return failure_message(
                    app,
                    integration_id,
                    "No ICS file uploaded yet.".to_owned(),
                )
                .await;
            };
            let bytes = match app.files().read(&path).await {
                Ok(bytes) => bytes,
                Err(_) => {
                    return failure_message(
                        app,
                        integration_id,
                        "The ICS file could not be read. Upload it again.".to_owned(),
                    )
                    .await;
                }
            };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            fetch = net::FetchResult::full(ics::read_events(&text, identity.as_deref()));
        }
        rules::Provider::IcsFeed => {
            let Some(url) = settings.feed_url.clone() else {
                return failure_message(app, integration_id, "The feed URL is not set.".to_owned())
                    .await;
            };
            match ics::fetch_feed(app, &url).await {
                Ok(text) => {
                    fetch = net::FetchResult::full(ics::read_events(&text, identity.as_deref()));
                }
                Err(e) => return failure_message(app, integration_id, e.message).await,
            }
        }
        rules::Provider::Caldav => {
            let username = settings.username.clone().unwrap_or_default();
            let sealed = stored.sealed_access.clone();
            let password = app
                .read(move |r| store::open_secret(r, &sealed))
                .await
                .unwrap_or_default();
            if username.is_empty() || password.is_empty() {
                return failure_message(
                    app,
                    integration_id,
                    "Missing CalDAV username/password. Save the connection again.".to_owned(),
                )
                .await;
            }
            let creds = caldav::Creds { username, password };
            let mut calendar_url = settings.calendar_url.clone();
            if calendar_url.is_none()
                && let Some(server) = settings.server_url.as_deref()
            {
                match caldav::discover_calendars(app, &creds, server).await {
                    Ok(calendars) => match calendars.first() {
                        Some(first) => calendar_url = Some(first.href.clone()),
                        None => {
                            return failure_message(
                                    app,
                                    integration_id,
                                    "No calendars found on server. Please configure calendar URL manually."
                                        .to_owned(),
                                )
                                .await;
                        }
                    },
                    Err(e) => return failure_message(app, integration_id, e.message).await,
                }
            }
            let Some(calendar_url) = calendar_url else {
                return failure_message(
                    app,
                    integration_id,
                    "No calendar selected. Please configure calendar URL or server URL first."
                        .to_owned(),
                )
                .await;
            };
            if direction.includes_import() {
                match caldav::fetch_events(
                    app,
                    &creds,
                    &calendar_url,
                    time_min,
                    time_max,
                    identity.as_deref(),
                )
                .await
                {
                    Ok(events) => fetch = events,
                    Err(e) => return failure_message(app, integration_id, e.message).await,
                }
            }
            if direction.includes_export() {
                let outgoing = app
                    .read(move |r| build_outgoing(r, user_id, time_min, time_max))
                    .await?;
                let links = read_links(app, integration_id).await?;
                let (count, errors, changes) =
                    export_caldav(app, &creds, &calendar_url, &outgoing, &links).await?;
                exported = count;
                export_errors = errors;
                link_changes = changes;
            }
        }
        rules::Provider::Google => {
            let mut access = match google_access(app, &stored).await {
                Ok(token) => token,
                Err(e) => return failure_message(app, integration_id, e.message).await,
            };
            let calendar_id = settings
                .calendar_id
                .clone()
                .unwrap_or_else(|| "primary".to_owned());
            if direction.includes_import() {
                let result = match google::fetch_events(
                    app,
                    &access,
                    &calendar_id,
                    time_min,
                    time_max,
                    stored.sync_token.as_deref(),
                )
                .await
                {
                    Err(e) if e.code == "google_unauthorized" => {
                        access = match google_access_fresh(app, &stored).await {
                            Ok(token) => token,
                            Err(e) => return failure_message(app, integration_id, e.message).await,
                        };
                        google::fetch_events(
                            app,
                            &access,
                            &calendar_id,
                            time_min,
                            time_max,
                            stored.sync_token.as_deref(),
                        )
                        .await
                    }
                    other => other,
                };
                match result {
                    Ok(events) => fetch = events,
                    Err(e) => return failure_message(app, integration_id, e.message).await,
                }
            }
            if direction.includes_export() {
                let outgoing = app
                    .read(move |r| build_outgoing(r, user_id, time_min, time_max))
                    .await?;
                let links = read_links(app, integration_id).await?;
                let (count, errors, changes) =
                    export_google(app, &access, &calendar_id, &outgoing, &links).await;
                exported = count;
                export_errors = errors;
                link_changes = changes;
            }
        }
        rules::Provider::Outlook => {
            let mut access = match outlook_access(app, &stored).await {
                Ok(token) => token,
                Err(e) => return failure_message(app, integration_id, e.message).await,
            };
            let calendar_id = settings
                .calendar_id
                .clone()
                .unwrap_or_else(|| "calendar".to_owned());
            if direction.includes_import() {
                let result = match outlook::fetch_events(
                    app,
                    &access,
                    &calendar_id,
                    time_min,
                    time_max,
                    stored.sync_token.as_deref(),
                )
                .await
                {
                    Err(e) if e.code == "outlook_unauthorized" => {
                        access = match outlook_access_fresh(app, &stored).await {
                            Ok(token) => token,
                            Err(e) => return failure_message(app, integration_id, e.message).await,
                        };
                        outlook::fetch_events(
                            app,
                            &access,
                            &calendar_id,
                            time_min,
                            time_max,
                            stored.sync_token.as_deref(),
                        )
                        .await
                    }
                    other => other,
                };
                match result {
                    Ok(events) => fetch = events,
                    Err(e) => return failure_message(app, integration_id, e.message).await,
                }
            }
            if direction.includes_export() {
                let outgoing = app
                    .read(move |r| build_outgoing(r, user_id, time_min, time_max))
                    .await?;
                let links = read_links(app, integration_id).await?;
                let (count, errors, changes) =
                    export_outlook(app, &access, &calendar_id, &outgoing, &links).await;
                exported = count;
                export_errors = errors;
                link_changes = changes;
            }
        }
    }
    let mut proposed = 0i64;
    let mut skipped = 0i64;
    let errors = export_errors;
    let token_update: Option<Option<String>> = if direction.includes_import()
        && matches!(provider, rules::Provider::Google | rules::Provider::Outlook)
    {
        Some(fetch.next_token.clone())
    } else {
        None
    };
    if direction.includes_import() {
        let mut meetings = Vec::with_capacity(fetch.events.len());
        let mut keep_ids = std::collections::HashSet::with_capacity(fetch.events.len());
        for event in fetch.events {
            keep_ids.insert(event.external_id.clone());
            if is_own_event(&event) {
                skipped += 1;
                continue;
            }
            meetings.push(store::NewMeeting {
                external_id: event.external_id,
                title: event.title,
                description: event.description,
                location: event.location,
                start: event.start,
                end: event.end,
                all_day: event.all_day,
            });
        }
        let deleted_ids = fetch.deleted_ids;
        let full_window = fetch.full.then_some((time_min, time_max));
        let saved = app
            .write(move |tx| {
                let saved = store::upsert_proposals(
                    tx,
                    integration_id,
                    user_id,
                    provider,
                    &meetings,
                    &deleted_ids,
                    &keep_ids,
                    full_window,
                )?;
                if let Some(token) = &token_update {
                    store::set_sync_token(tx, integration_id, token.as_deref())?;
                }
                Ok(saved)
            })
            .await?;
        proposed += saved.created;
        skipped += saved.skipped;
    }

    let message = summary_message(proposed, skipped, exported, &errors);
    let errors_for_run = errors.clone();
    let message_for_run = message.clone();
    let (_, event) = app
        .write(move |tx| {
            for change in link_changes {
                match change {
                    LinkChange::Set {
                        kind,
                        local_id,
                        external_id,
                        external_href,
                    } => store::set_link(
                        tx,
                        integration_id,
                        kind,
                        local_id,
                        &external_id,
                        external_href.as_deref(),
                    )?,
                    LinkChange::Remove { id } => store::remove_link(tx, id)?,
                }
            }
            store::finish_sync(
                tx,
                integration_id,
                user_id,
                &store::SyncRun {
                    success: true,
                    direction,
                    message: &message_for_run,
                    imported: proposed,
                    proposed,
                    skipped,
                    exported,
                    errors: &errors_for_run,
                },
            )
        })
        .await?;
    Ok(SyncResult {
        success: true,
        ok: true,
        message,
        integration_id,
        sync_event_id: event.id,
        time_entry_id: None,
        sync_event: event,
        imported: proposed,
        proposed,
        skipped,
        exported,
        errors,
    })
}

fn ok_test(message: String, calendars: Option<Vec<TestCalendar>>) -> TestResult {
    TestResult {
        success: true,
        message,
        calendars,
    }
}

fn bad_test(message: String) -> TestResult {
    TestResult {
        success: false,
        message,
        calendars: None,
    }
}

/// Tests the connection of one integration and lists its calendars when the provider knows them.
pub async fn test_integration(app: &App, integration_id: i64) -> Result<TestResult> {
    let stored = app
        .read(move |r| store::find(r, integration_id))
        .await?
        .ok_or_else(|| Error::not_found("Calendar integration not found"))?;
    let integration = stored.integration.clone();
    if !integration.is_active {
        return Ok(bad_test("Integration not configured".to_owned()));
    }
    let settings = integration.sync_settings.clone();
    let identity = settings.email.clone().or_else(|| settings.username.clone());
    let result = match integration.provider {
        rules::Provider::Google => match google_access(app, &stored).await {
            Ok(mut token) => {
                let reply = match google::test_connection(app, &token).await {
                    Err(e) if e.code == "google_unauthorized" => {
                        match google_access_fresh(app, &stored).await {
                            Ok(fresh) => {
                                token = fresh;
                                google::test_connection(app, &token).await
                            }
                            Err(e) => Err(e),
                        }
                    }
                    other => other,
                };
                match reply {
                    Ok((message, calendars)) => ok_test(
                        message,
                        Some(
                            calendars
                                .into_iter()
                                .map(|c| TestCalendar {
                                    id: c.id,
                                    name: c.name,
                                    primary: c.primary,
                                })
                                .collect(),
                        ),
                    ),
                    Err(e) => bad_test(e.message),
                }
            }
            Err(e) => bad_test(e.message),
        },
        rules::Provider::Outlook => match outlook_access(app, &stored).await {
            Ok(mut token) => {
                let reply = match outlook::test_connection(app, &token).await {
                    Err(e) if e.code == "outlook_unauthorized" => {
                        match outlook_access_fresh(app, &stored).await {
                            Ok(fresh) => {
                                token = fresh;
                                outlook::test_connection(app, &token).await
                            }
                            Err(e) => Err(e),
                        }
                    }
                    other => other,
                };
                match reply {
                    Ok((message, calendars)) => ok_test(
                        message,
                        Some(
                            calendars
                                .into_iter()
                                .map(|c| TestCalendar {
                                    id: c.id,
                                    name: c.name,
                                    primary: c.primary,
                                })
                                .collect(),
                        ),
                    ),
                    Err(e) => bad_test(e.message),
                }
            }
            Err(e) => bad_test(e.message),
        },
        rules::Provider::Caldav => {
            let username = settings.username.clone().unwrap_or_default();
            let sealed = stored.sealed_access.clone();
            let password = app
                .read(move |r| store::open_secret(r, &sealed))
                .await
                .unwrap_or_default();
            if username.is_empty() || password.is_empty() {
                bad_test(
                    "No credentials configured. Please set up username and password.".to_owned(),
                )
            } else if settings.server_url.is_none() && settings.calendar_url.is_none() {
                bad_test("Either server URL or calendar URL must be configured.".to_owned())
            } else {
                let creds = caldav::Creds { username, password };
                let mut calendars: Vec<caldav::CalDavCalendar> = Vec::new();
                let mut failure: Option<String> = None;
                if let Some(server) = settings.server_url.as_deref() {
                    match caldav::discover_calendars(app, &creds, server).await {
                        Ok(found) => calendars = found,
                        Err(e) => {
                            if settings.calendar_url.is_none() {
                                failure = Some(format!(
                                    "Failed to discover calendars from server: {}",
                                    e.message
                                ));
                            }
                        }
                    }
                }
                if failure.is_none()
                    && let Some(url) = settings.calendar_url.as_deref()
                {
                    let now = app.now();
                    if let Err(e) = caldav::fetch_events(
                        app,
                        &creds,
                        url,
                        now.add_seconds(-86400),
                        now.add_seconds(86400),
                        identity.as_deref(),
                    )
                    .await
                    {
                        failure =
                            Some(format!("Failed to access calendar at {url}: {}", e.message));
                    }
                }
                match failure {
                    Some(message) => bad_test(message),
                    None if settings.server_url.is_some() => ok_test(
                        format!("Connected to CalDAV. Found {} calendars.", calendars.len()),
                        Some(
                            calendars
                                .into_iter()
                                .map(|c| TestCalendar {
                                    id: c.href,
                                    name: c.name,
                                    primary: false,
                                })
                                .collect(),
                        ),
                    ),
                    None => ok_test("Connected to CalDAV calendar.".to_owned(), None),
                }
            }
        }
        rules::Provider::IcsFile => match settings.file_path.clone() {
            None => bad_test("No ICS file uploaded yet.".to_owned()),
            Some(path) => match app.files().read(&path).await {
                Ok(bytes) => {
                    let events =
                        ics::read_events(&String::from_utf8_lossy(&bytes), identity.as_deref());
                    ok_test(
                        format!("Read {} events from the ICS file.", events.len()),
                        None,
                    )
                }
                Err(_) => bad_test("The ICS file could not be read. Upload it again.".to_owned()),
            },
        },
        rules::Provider::IcsFeed => match settings.feed_url.clone() {
            None => bad_test("The feed URL is not set.".to_owned()),
            Some(url) => match ics::fetch_feed(app, &url).await {
                Ok(text) => {
                    let events = ics::read_events(&text, identity.as_deref());
                    ok_test(
                        format!("Read {} events from the calendar feed.", events.len()),
                        None,
                    )
                }
                Err(e) => bad_test(e.message),
            },
        },
    };
    Ok(result)
}

/// The clock job: syncs the connections that are on, have `auto_sync`, and whose interval passed.
pub async fn sync_due_job(app: App) -> Result<()> {
    let now = app.now();
    let ids = app.read(move |r| store::sync_due(r, now)).await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        let _ = sync_integration(&app, id).await;
    }
    Ok(())
}
