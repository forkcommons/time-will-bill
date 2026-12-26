//! Outlook Calendar through the Microsoft Graph API v1.0: OAuth, events and the calls of the old
//! `outlook_calendar` connector. See `tools/services/microsoft-graph-calendar/SOURCE.md` and
//! `tools/services/microsoft-oauth/SOURCE.md`.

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

fn api_error(status: u16) -> Error {
    match status {
        401 => bad_reply(
            "Microsoft refused the access token (HTTP 401). It will be renewed on the next sync.",
            "outlook_unauthorized",
        ),
        403 => bad_reply(
            "Microsoft refused the permission (HTTP 403). Connect Outlook Calendar again and allow the calendar access.",
            "outlook_forbidden",
        ),
        404 => bad_reply(
            "Microsoft could not find this calendar or event (HTTP 404). Check the calendar ID in the connection settings.",
            "outlook_not_found",
        ),
        409 => bad_reply(
            "Microsoft reported a conflict (HTTP 409).",
            "outlook_conflict",
        ),
        410 => bad_reply(
            "The Outlook sync state expired (HTTP 410). A full sync will be done.",
            "outlook_gone",
        ),
        429 => bad_reply(
            "Microsoft asked to slow down (HTTP 429). Try again later.",
            "outlook_too_many",
        ),
        _ => bad_reply(
            &format!("Microsoft returned HTTP {status}."),
            "outlook_failed",
        ),
    }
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

/// The Microsoft identity platform authorization URL with PKCE (`S256`), as its OAuth 2.0
/// authorization code flow documents.
pub fn authorization_url(
    client_id: &str,
    tenant_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let query = net::form(&[
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", redirect_uri),
        ("response_mode", "query"),
        ("scope", &OUTLOOK_SCOPES.join(" ")),
        ("state", state),
        ("prompt", "consent"),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
    ]);
    format!("{AUTH_BASE_URL}/{tenant_id}/oauth2/v2.0/authorize?{query}")
}

fn token_url(tenant_id: &str) -> String {
    format!("{AUTH_BASE_URL}/{tenant_id}/oauth2/v2.0/token")
}

async fn fetch_user(app: &App, access_token: &str) -> Option<String> {
    let reply = net::send_with_retry(app, || {
        http::Request::get(format!("{GRAPH_BASE_URL}/me"))
            .header("authorization", format!("Bearer {access_token}"))
    })
    .await
    .ok()?;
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
    app.now().add_seconds((seconds - 60).max(0))
}

pub async fn exchange_code(
    app: &App,
    client_id: &str,
    client_secret: &str,
    tenant_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<Tokens> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("grant_type", "authorization_code"),
        ("scope", &OUTLOOK_SCOPES.join(" ")),
        ("code_verifier", code_verifier),
    ]);
    let url = token_url(tenant_id);
    let reply = net::send_with_retry(app, || {
        http::Request::post(url.clone()).body(
            "application/x-www-form-urlencoded",
            body.clone().into_bytes(),
        )
    })
    .await?;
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
    let url = token_url(tenant_id);
    let reply = net::send_with_retry(app, || {
        http::Request::post(url.clone()).body(
            "application/x-www-form-urlencoded",
            body.clone().into_bytes(),
        )
    })
    .await?;
    if !reply.ok() {
        if net::is_revoked_body(&reply.text()) {
            return Err(bad_reply(
                "Microsoft access was taken away or the connection expired. Connect Outlook Calendar again.",
                "revoked",
            ));
        }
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
    let mut calendars = Vec::new();
    let mut next: Option<String> = Some(format!("{GRAPH_BASE_URL}/me/calendars"));
    let mut pages = 0;
    while let Some(url) = next.take() {
        let reply = net::send_with_retry(app, || {
            http::Request::get(url.clone())
                .header("authorization", format!("Bearer {access_token}"))
        })
        .await?;
        if !reply.ok() {
            return Err(api_error(reply.status));
        }
        let data: Value = reply.json()?;
        let items = data
            .get("value")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for cal in items {
            calendars.push(CalendarChoice {
                id: net::json_text(&cal, "id").unwrap_or_else(|| "calendar".to_owned()),
                name: net::json_text(&cal, "name").unwrap_or_else(|| "Calendar".to_owned()),
                primary: cal
                    .get("isDefaultCalendar")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
        next = net::json_text(&data, "@odata.nextLink");
        pages += 1;
        if pages >= 1000 {
            break;
        }
    }
    Ok((
        format!(
            "Connected to Outlook Calendar. Found {} calendars.",
            calendars.len()
        ),
        calendars,
    ))
}

/// The calendar path of Graph: the default calendar is `/me/calendar`, a chosen one is
/// `/me/calendars/{id}`. `"calendar"` and `"primary"` mean the default calendar, as the old program
/// stored them.
fn calendar_path(calendar_id: &str) -> String {
    let id = calendar_id.trim();
    if id.is_empty() || id == "calendar" || id == "primary" {
        format!("{GRAPH_BASE_URL}/me/calendar")
    } else {
        format!("{GRAPH_BASE_URL}/me/calendars/{}", net::path_part(id))
    }
}

fn events_url(calendar_id: &str) -> String {
    format!("{}/events", calendar_path(calendar_id))
}

fn event_url(calendar_id: &str, event_id: &str) -> String {
    format!(
        "{}/events/{}",
        calendar_path(calendar_id),
        net::path_part(event_id)
    )
}

fn read_items(items: Vec<Value>, out: &mut net::FetchResult) {
    for item in items {
        let Some(id) = net::json_text(&item, "id") else {
            continue;
        };
        if item.get("@removed").is_some() {
            out.deleted_ids.push(id);
            continue;
        }
        if item
            .get("isCancelled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            out.deleted_ids.push(id);
            continue;
        }
        if item
            .get("responseStatus")
            .and_then(|r| r.get("response"))
            .and_then(Value::as_str)
            == Some("declined")
        {
            out.deleted_ids.push(id);
            continue;
        }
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
        // Graph sends Windows time zone names ("Pacific Standard Time") next to the wall time.
        let (Some(start), Some(end)) = (
            rules::parse_instant(
                start_text,
                start_obj.get("timeZone").and_then(Value::as_str),
            ),
            rules::parse_instant(end_text, end_obj.get("timeZone").and_then(Value::as_str)),
        ) else {
            continue;
        };
        if end <= start {
            continue;
        }
        let all_day = item
            .get("isAllDay")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.events.push(FetchedEvent {
            external_id: id,
            title,
            description,
            location,
            start,
            end,
            all_day,
        });
    }
}

/// Reads the changes of a calendar with the calendarView delta function. Without a delta link the
/// first full set for the time window is read and a delta link comes back; later calls use that
/// link. A 410 means the link expired: the whole window is read again and `full` is true.
pub async fn fetch_events(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    time_min: Instant,
    time_max: Instant,
    delta_link: Option<&str>,
) -> Result<net::FetchResult> {
    if let Some(link) = delta_link {
        let (status, mut out) = delta_pages(app, access_token, link).await?;
        if status == 200 {
            out.full = false;
            return Ok(out);
        }
        if status != 410 {
            return Err(api_error(status));
        }
    }
    let start_text = rules::iso_utc(time_min);
    let end_text = rules::iso_utc(time_max);
    let query = net::form(&[
        ("startDateTime", start_text.as_str()),
        ("endDateTime", end_text.as_str()),
    ]);
    let url = format!("{}/calendarView/delta?{query}", calendar_path(calendar_id));
    let (status, mut out) = delta_pages(app, access_token, &url).await?;
    if status != 200 {
        return Err(api_error(status));
    }
    out.full = true;
    Ok(out)
}

/// Follows `@odata.nextLink` pages and reads `value`, the deleted items and `@odata.deltaLink`.
async fn delta_pages(
    app: &App,
    access_token: &str,
    first_url: &str,
) -> Result<(u16, net::FetchResult)> {
    let mut out = net::FetchResult::default();
    let mut next: Option<String> = Some(first_url.to_owned());
    let mut pages = 0;
    while let Some(url) = next.take() {
        let reply = net::send_with_retry(app, || {
            http::Request::get(url.clone())
                .header("authorization", format!("Bearer {access_token}"))
                .header("prefer", "odata.maxpagesize=100")
        })
        .await?;
        if reply.status != 200 {
            return Ok((reply.status, out));
        }
        let data: Value = reply.json()?;
        let items = data
            .get("value")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        read_items(items, &mut out);
        if let Some(token) = net::json_text(&data, "@odata.deltaLink") {
            out.next_token = Some(token);
        }
        next = net::json_text(&data, "@odata.nextLink");
        pages += 1;
        if pages >= 1000 {
            break;
        }
    }
    Ok((200, out))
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

pub async fn create_event(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    event: &OutboundEvent,
) -> Result<String> {
    let payload = body_of(event);
    let bytes = serde_json::to_vec(&payload)?;
    let url = events_url(calendar_id);
    let reply = net::send_with_retry(app, || {
        http::Request::post(url.clone())
            .header("authorization", format!("Bearer {access_token}"))
            .body("application/json", bytes.clone())
    })
    .await?;
    if !reply.ok() {
        return Err(api_error(reply.status));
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
    let bytes = serde_json::to_vec(&payload)?;
    let url = event_url(calendar_id, event_id);
    let reply = net::send_with_retry(app, || {
        http::Request::new(http::Method::PATCH, url.clone())
            .header("authorization", format!("Bearer {access_token}"))
            .body("application/json", bytes.clone())
    })
    .await?;
    if !reply.ok() {
        return Err(api_error(reply.status));
    }
    Ok(())
}

pub async fn delete_event(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    event_id: &str,
) -> Result<()> {
    let url = event_url(calendar_id, event_id);
    let reply = net::send_with_retry(app, || {
        http::Request::new(http::Method::DELETE, url.clone())
            .header("authorization", format!("Bearer {access_token}"))
    })
    .await?;
    if !reply.ok() && reply.status != 404 {
        return Err(api_error(reply.status));
    }
    Ok(())
}
