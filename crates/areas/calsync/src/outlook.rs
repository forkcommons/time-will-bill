//! Outlook Calendar through the Microsoft Graph API: OAuth, events and the calls of the old
//! `outlook_calendar` connector.

use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{App, Error, Instant, Result, http};

use crate::net::{self, FetchedEvent, OutboundEvent};
use crate::rules::{self, OUTLOOK_SCOPES};

pub const GRAPH_BASE_URL: &str = "https://graph.microsoft.com/v1.0";
pub const AUTH_BASE_URL: &str = "https://login.microsoftonline.com";

fn bad_reply(message: &str, code: &'static str) -> Error {
    Error::new(StatusCode::BAD_GATEWAY, code, message)
}

pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Instant,
    pub email: Option<String>,
}

/// The tenant of the office setting, else `common` for multi-tenant apps.
pub fn tenant(tenant_setting: &str) -> String {
    let text = tenant_setting.trim();
    if text.is_empty() {
        "common".to_owned()
    } else {
        text.to_owned()
    }
}

pub fn authorization_url(
    client_id: &str,
    tenant_id: &str,
    redirect_uri: &str,
    state: &str,
) -> String {
    let query = net::form(&[
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", redirect_uri),
        ("response_mode", "query"),
        ("scope", &OUTLOOK_SCOPES.join(" ")),
        ("state", state),
        ("prompt", "consent"),
    ]);
    format!("{AUTH_BASE_URL}/{tenant_id}/oauth2/v2.0/authorize?{query}")
}

fn token_url(tenant_id: &str) -> String {
    format!("{AUTH_BASE_URL}/{tenant_id}/oauth2/v2.0/token")
}

async fn fetch_user(app: &App, access_token: &str) -> Option<String> {
    let request = http::Request::get(format!("{GRAPH_BASE_URL}/me"))
        .header("authorization", format!("Bearer {access_token}"));
    let reply = app.send(request).await.ok()?;
    if reply.status != 200 {
        return None;
    }
    let data: Value = reply.json().ok()?;
    net::json_text(&data, "mail").or_else(|| net::json_text(&data, "userPrincipalName"))
}

fn expires_from(app: &App, data: &Value) -> Instant {
    let seconds = data
        .get("expires_in")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(3600);
    app.now().add_seconds(seconds.max(0))
}

pub async fn exchange_code(
    app: &App,
    client_id: &str,
    client_secret: &str,
    tenant_id: &str,
    code: &str,
    redirect_uri: &str,
) -> Result<Tokens> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("grant_type", "authorization_code"),
        ("scope", &OUTLOOK_SCOPES.join(" ")),
    ]);
    let request = http::Request::post(token_url(tenant_id))
        .body("application/x-www-form-urlencoded", body.into_bytes());
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            "Microsoft did not accept the sign-in. Try to connect again.",
            "outlook_token_failed",
        ));
    }
    let data: Value = reply.json()?;
    let access_token = net::json_text(&data, "access_token").ok_or_else(|| {
        bad_reply(
            "Microsoft did not send an access token. Try to connect again.",
            "outlook_token_failed",
        )
    })?;
    let email = fetch_user(app, &access_token).await;
    Ok(Tokens {
        access_token,
        refresh_token: net::json_text(&data, "refresh_token"),
        expires_at: expires_from(app, &data),
        email,
    })
}

pub async fn refresh(
    app: &App,
    client_id: &str,
    client_secret: &str,
    tenant_id: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>, Instant)> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token"),
        ("scope", &OUTLOOK_SCOPES.join(" ")),
    ]);
    let request = http::Request::post(token_url(tenant_id))
        .body("application/x-www-form-urlencoded", body.into_bytes());
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            "Microsoft did not renew the connection. Connect Outlook Calendar again.",
            "outlook_refresh_failed",
        ));
    }
    let data: Value = reply.json()?;
    let access = net::json_text(&data, "access_token").ok_or_else(|| {
        bad_reply(
            "Microsoft did not send an access token. Connect Outlook Calendar again.",
            "outlook_refresh_failed",
        )
    })?;
    Ok((
        access,
        net::json_text(&data, "refresh_token"),
        expires_from(app, &data),
    ))
}

pub struct CalendarChoice {
    pub id: String,
    pub name: String,
    pub primary: bool,
}

pub async fn test_connection(
    app: &App,
    access_token: &str,
) -> Result<(String, Vec<CalendarChoice>)> {
    let request = http::Request::get(format!("{GRAPH_BASE_URL}/me/calendars"))
        .header("authorization", format!("Bearer {access_token}"));
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_failed",
        ));
    }
    let data: Value = reply.json()?;
    let items = data
        .get("value")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let calendars: Vec<CalendarChoice> = items
        .iter()
        .map(|cal| CalendarChoice {
            id: net::json_text(cal, "id").unwrap_or_else(|| "calendar".to_owned()),
            name: net::json_text(cal, "name").unwrap_or_else(|| "Calendar".to_owned()),
            primary: cal
                .get("isDefaultCalendar")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
        .collect();
    Ok((
        format!(
            "Connected to Outlook Calendar. Found {} calendars.",
            calendars.len()
        ),
        calendars,
    ))
}

pub async fn fetch_events(
    app: &App,
    access_token: &str,
    time_min: Instant,
    time_max: Instant,
) -> Result<Vec<FetchedEvent>> {
    let query = net::form(&[
        ("startDateTime", &rules::iso_utc(time_min)),
        ("endDateTime", &rules::iso_utc(time_max)),
        ("$orderby", "start/dateTime"),
        ("$top", "100"),
    ]);
    let url = format!("{GRAPH_BASE_URL}/me/calendarView?{query}");
    let request = http::Request::get(url)
        .header("authorization", format!("Bearer {access_token}"))
        .header("prefer", "outlook.timezone=\"UTC\"");
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_failed",
        ));
    }
    let data: Value = reply.json()?;
    let items = data
        .get("value")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in items {
        if item
            .get("isCancelled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(id) = net::json_text(&item, "id") else {
            continue;
        };
        let title = net::json_text(&item, "subject")
            .unwrap_or_else(|| "Imported Calendar Event".to_owned());
        let description = item.get("body").and_then(|b| net::json_text(b, "content"));
        let location = item
            .get("location")
            .and_then(|l| net::json_text(l, "displayName"));
        let start_obj = item.get("start").cloned().unwrap_or(Value::Null);
        let end_obj = item.get("end").cloned().unwrap_or(Value::Null);
        let (Some(start_text), Some(end_text)) = (
            start_obj.get("dateTime").and_then(Value::as_str),
            end_obj.get("dateTime").and_then(Value::as_str),
        ) else {
            continue;
        };
        let (Some(start), Some(end)) = (
            rules::parse_instant(
                start_text,
                start_obj.get("timeZone").and_then(Value::as_str),
            ),
            rules::parse_instant(end_text, end_obj.get("timeZone").and_then(Value::as_str)),
        ) else {
            continue;
        };
        let all_day = item
            .get("isAllDay")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.push(FetchedEvent {
            external_id: id,
            title,
            description,
            location,
            start,
            end,
            all_day,
        });
    }
    Ok(out)
}

fn body_of(event: &OutboundEvent) -> Value {
    let (start_dt, end_dt) = match event.all_day {
        Some((first, last_exclusive)) => {
            let start = crate::net::date_start_utc(first)
                .map(rules::iso_utc_no_z)
                .unwrap_or_default();
            let end = crate::net::date_start_utc(last_exclusive)
                .map(rules::iso_utc_no_z)
                .unwrap_or_default();
            (start, end)
        }
        None => (
            rules::iso_utc_no_z(event.start),
            rules::iso_utc_no_z(event.end),
        ),
    };
    json!({
        "subject": event.title,
        "body": {"contentType": "text", "content": event.description},
        "start": {"dateTime": start_dt, "timeZone": "UTC"},
        "end": {"dateTime": end_dt, "timeZone": "UTC"},
        "isAllDay": event.all_day.is_some(),
    })
}

fn events_url(calendar_id: &str) -> String {
    format!(
        "{GRAPH_BASE_URL}/me/calendars/{}/events",
        net::path_part(calendar_id)
    )
}

pub async fn create_event(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    event: &OutboundEvent,
) -> Result<String> {
    let payload = body_of(event);
    let request = http::Request::post(events_url(calendar_id))
        .header("authorization", format!("Bearer {access_token}"))
        .json(&payload)?;
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_failed",
        ));
    }
    let data: Value = reply.json()?;
    net::json_text(&data, "id")
        .ok_or_else(|| bad_reply("Microsoft did not send an event id.", "outlook_failed"))
}

pub async fn update_event(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    event_id: &str,
    event: &OutboundEvent,
) -> Result<()> {
    let payload = body_of(event);
    let url = format!("{}/{}", events_url(calendar_id), net::path_part(event_id));
    let request = http::Request::new(http::Method::PATCH, url)
        .header("authorization", format!("Bearer {access_token}"))
        .json(&payload)?;
    let reply = app.send(request).await?;
    if !reply.ok() {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_failed",
        ));
    }
    Ok(())
}

pub async fn delete_event(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    event_id: &str,
) -> Result<()> {
    let url = format!("{}/{}", events_url(calendar_id), net::path_part(event_id));
    let request = http::Request::new(http::Method::DELETE, url)
        .header("authorization", format!("Bearer {access_token}"));
    let reply = app.send(request).await?;
    if !reply.ok() && reply.status != 404 {
        return Err(bad_reply(
            &format!("Microsoft returned HTTP {}.", reply.status),
            "outlook_failed",
        ));
    }
    Ok(())
}
