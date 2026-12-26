//! Google Calendar: OAuth, events and the REST calls of the old `google_calendar_connector` and
//! `google_calendar`. Shapes and limits follow the Google Calendar API v3 discovery document and
//! the Google OAuth 2.0 web server flow (see `tools/services/google-calendar/SOURCE.md`).

use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{App, Error, Instant, Result, http};

use crate::net::{self, FetchedEvent, OutboundEvent};
use crate::rules::{self, GOOGLE_SCOPES};

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
pub const CALENDAR_API: &str = "https://www.googleapis.com/calendar/v3";
pub const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
pub const TT_MARKER: &str = "[TT]";

fn bad_reply(message: &str, code: &'static str) -> Error {
    Error::new(StatusCode::BAD_GATEWAY, code, message)
}

fn api_error(status: u16) -> Error {
    match status {
        401 => bad_reply(
            "Google refused the access token (HTTP 401). It will be renewed on the next sync.",
            "google_unauthorized",
        ),
        403 => bad_reply(
            "Google refused the permission (HTTP 403). Connect Google Calendar again and allow the calendar access.",
            "google_forbidden",
        ),
        404 => bad_reply(
            "Google could not find this calendar (HTTP 404). Check the calendar ID in the connection settings.",
            "google_not_found",
        ),
        409 => bad_reply("Google reported a conflict (HTTP 409).", "google_conflict"),
        429 => bad_reply(
            "Google asked to slow down (HTTP 429). Try again later.",
            "google_too_many",
        ),
        _ => bad_reply(&format!("Google returned HTTP {status}."), "google_failed"),
    }
}

pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Instant,
    pub email: Option<String>,
}

pub fn authorization_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    let query = net::form(&[
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", &GOOGLE_SCOPES.join(" ")),
        ("access_type", "offline"),
        ("include_granted_scopes", "true"),
        ("prompt", "consent"),
        ("state", state),
    ]);
    format!("{AUTH_URL}?{query}")
}

async fn fetch_userinfo(app: &App, access_token: &str) -> Option<String> {
    let reply = net::send_with_retry(app, || {
        http::Request::get(USERINFO_URL).header("authorization", format!("Bearer {access_token}"))
    })
    .await
    .ok()?;
    if !reply.ok() {
        return None;
    }
    let data: Value = reply.json().ok()?;
    net::json_text(&data, "email")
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
    code: &str,
    redirect_uri: &str,
) -> Result<Tokens> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("code", code),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ]);
    let reply = net::send_with_retry(app, || {
        http::Request::post(TOKEN_URL).body(
            "application/x-www-form-urlencoded",
            body.clone().into_bytes(),
        )
    })
    .await?;
    if reply.status != 200 {
        return Err(bad_reply(
            "Google did not accept the sign-in. Try to connect again.",
            "google_token_failed",
        ));
    }
    let data: Value = reply.json()?;
    let access_token = net::json_text(&data, "access_token").ok_or_else(|| {
        bad_reply(
            "Google did not send an access token. Try to connect again.",
            "google_token_failed",
        )
    })?;
    let email = fetch_userinfo(app, &access_token).await;
    Ok(Tokens {
        access_token,
        refresh_token: net::json_text(&data, "refresh_token"),
        expires_at: expires_from(app, &data),
        email,
    })
}

/// Renews the access token. Returns the new access token, the new refresh token when Google replaced
/// it (the client must then discard the old one), and the new expiry.
pub async fn refresh(
    app: &App,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>, Instant)> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ]);
    let reply = net::send_with_retry(app, || {
        http::Request::post(TOKEN_URL).body(
            "application/x-www-form-urlencoded",
            body.clone().into_bytes(),
        )
    })
    .await?;
    if reply.status != 200 {
        if net::is_revoked_body(&reply.text()) {
            return Err(bad_reply(
                "Google access was taken away or the connection expired. Connect Google Calendar again.",
                "revoked",
            ));
        }
        return Err(bad_reply(
            "Google did not renew the connection. Connect Google Calendar again.",
            "google_refresh_failed",
        ));
    }
    let data: Value = reply.json()?;
    let access = net::json_text(&data, "access_token").ok_or_else(|| {
        bad_reply(
            "Google did not send an access token. Connect Google Calendar again.",
            "google_refresh_failed",
        )
    })?;
    Ok((
        access,
        net::json_text(&data, "refresh_token"),
        expires_from(app, &data),
    ))
}

/// Best effort: tells Google that the connection is over.
pub async fn revoke(app: &App, token: &str) {
    if token.is_empty() {
        return;
    }
    let url = format!("{REVOKE_URL}?token={}", net::encode(token));
    let request =
        http::Request::post(url).header("content-type", "application/x-www-form-urlencoded");
    let _ = app.send(request).await;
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
    let base_url = format!("{CALENDAR_API}/users/me/calendarList");
    let mut calendars = Vec::new();
    let mut page_token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut params: Vec<(&str, String)> = vec![("maxResults", "100".to_owned())];
        if let Some(token) = &page_token {
            params.push(("pageToken", token.clone()));
        }
        let query = net::form(
            &params
                .iter()
                .map(|(k, v)| (*k, v.as_str()))
                .collect::<Vec<_>>(),
        );
        let url = format!("{base_url}?{query}");
        let reply = net::send_with_retry(app, || {
            http::Request::get(url.clone())
                .header("authorization", format!("Bearer {access_token}"))
        })
        .await?;
        if reply.status != 200 {
            return Err(api_error(reply.status));
        }
        let data: Value = reply.json()?;
        let items = data
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for cal in items {
            calendars.push(CalendarChoice {
                id: net::json_text(&cal, "id").unwrap_or_else(|| "primary".to_owned()),
                name: net::json_text(&cal, "summary")
                    .unwrap_or_else(|| "Primary Calendar".to_owned()),
                primary: cal.get("primary").and_then(Value::as_bool).unwrap_or(false),
            });
        }
        page_token = net::json_text(&data, "nextPageToken");
        pages += 1;
        if page_token.is_none() || pages >= 1000 {
            break;
        }
    }
    Ok((
        format!("Connected ({} calendars)", calendars.len()),
        calendars,
    ))
}

/// One page loop over `events.list`. The params without `pageToken` stay the same for every page,
/// as the sync guide asks. Returns the HTTP status, the items and `nextSyncToken` of the last page.
async fn event_pages(
    app: &App,
    access_token: &str,
    events_url: &str,
    base_params: &[(&str, String)],
) -> Result<(u16, Vec<Value>, Option<String>)> {
    let mut items = Vec::new();
    let mut page_token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut query = net::form(
            &base_params
                .iter()
                .map(|(k, v)| (*k, v.as_str()))
                .collect::<Vec<_>>(),
        );
        if let Some(token) = &page_token {
            if !query.is_empty() {
                query.push('&');
            }
            query.push_str(&net::form(&[("pageToken", token.as_str())]));
        }
        let url = format!("{events_url}?{query}");
        let reply = net::send_with_retry(app, || {
            http::Request::get(url.clone())
                .header("authorization", format!("Bearer {access_token}"))
        })
        .await?;
        if reply.status != 200 {
            return Ok((reply.status, Vec::new(), None));
        }
        let data: Value = reply.json()?;
        items.extend(
            data.get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        page_token = net::json_text(&data, "nextPageToken");
        let next_sync = net::json_text(&data, "nextSyncToken");
        pages += 1;
        if page_token.is_none() || pages >= 1000 {
            return Ok((200, items, next_sync));
        }
    }
}

fn declined_by_self(item: &Value) -> bool {
    item.get("attendees")
        .and_then(Value::as_array)
        .is_some_and(|attendees| {
            attendees.iter().any(|a| {
                a.get("self").and_then(Value::as_bool).unwrap_or(false)
                    && a.get("responseStatus").and_then(Value::as_str) == Some("declined")
            })
        })
}

fn read_items(items: Vec<Value>, out: &mut net::FetchResult) {
    for item in items {
        let Some(id) = net::json_text(&item, "id") else {
            continue;
        };
        if item.get("status").and_then(Value::as_str) == Some("cancelled") {
            out.deleted_ids.push(id);
            continue;
        }
        if declined_by_self(&item) {
            out.deleted_ids.push(id);
            continue;
        }
        let title = net::json_text(&item, "summary")
            .unwrap_or_else(|| "Imported Calendar Event".to_owned());
        let description = net::json_text(&item, "description");
        let location = net::json_text(&item, "location");
        let start_obj = item.get("start").cloned().unwrap_or(Value::Null);
        let end_obj = item.get("end").cloned().unwrap_or(Value::Null);
        let (start, end, all_day) = if let (Some(s), Some(e)) = (
            start_obj.get("dateTime").and_then(Value::as_str),
            end_obj.get("dateTime").and_then(Value::as_str),
        ) {
            let (Some(start), Some(end)) = (
                rules::parse_instant(s, start_obj.get("timeZone").and_then(Value::as_str)),
                rules::parse_instant(e, end_obj.get("timeZone").and_then(Value::as_str)),
            ) else {
                continue;
            };
            (start, end, false)
        } else if let (Some(sd), Some(ed)) = (
            start_obj.get("date").and_then(Value::as_str),
            end_obj.get("date").and_then(Value::as_str),
        ) {
            let (Some(sd), Some(ed)) = (net::date_of_text(sd), net::date_of_text(ed)) else {
                continue;
            };
            let (Some(start), Some(end)) = (net::date_start_utc(sd), net::date_start_utc(ed))
            else {
                continue;
            };
            (start, end, true)
        } else {
            continue;
        };
        if end <= start {
            continue;
        }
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

/// Reads events between two moments. With a sync token only the changes since the last sync are
/// asked for (the query may not combine `syncToken` with `timeMin`, `timeMax` or `orderBy`). A 410
/// means the token expired: the whole window is fetched again and `full` is true.
pub async fn fetch_events(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    time_min: Instant,
    time_max: Instant,
    sync_token: Option<&str>,
) -> Result<net::FetchResult> {
    let url = format!(
        "{CALENDAR_API}/calendars/{}/events",
        net::path_part(calendar_id)
    );
    if let Some(token) = sync_token {
        let params = vec![
            ("singleEvents", "true".to_owned()),
            ("maxResults", "100".to_owned()),
            ("syncToken", token.to_owned()),
        ];
        let (status, items, next_sync) = event_pages(app, access_token, &url, &params).await?;
        if status == 200 {
            let mut out = net::FetchResult {
                events: Vec::new(),
                deleted_ids: Vec::new(),
                next_token: next_sync,
                full: false,
            };
            read_items(items, &mut out);
            return Ok(out);
        }
        if status != 410 {
            return Err(api_error(status));
        }
    }
    let params = vec![
        ("timeMin", rules::iso_utc(time_min)),
        ("timeMax", rules::iso_utc(time_max)),
        ("singleEvents", "true".to_owned()),
        ("orderBy", "startTime".to_owned()),
        ("maxResults", "100".to_owned()),
    ];
    let (status, items, next_sync) = event_pages(app, access_token, &url, &params).await?;
    if status != 200 {
        return Err(api_error(status));
    }
    let mut out = net::FetchResult {
        events: Vec::new(),
        deleted_ids: Vec::new(),
        next_token: next_sync,
        full: true,
    };
    read_items(items, &mut out);
    Ok(out)
}

fn body_of(event: &OutboundEvent) -> Value {
    let mut body = json!({
        "summary": event.title,
        "description": event.description,
    });
    match event.all_day {
        Some((first, last_exclusive)) => {
            body["start"] = json!({"date": first.to_string()});
            body["end"] = json!({"date": last_exclusive.to_string()});
        }
        None => {
            body["start"] = json!({"dateTime": rules::iso_utc(event.start), "timeZone": "UTC"});
            body["end"] = json!({"dateTime": rules::iso_utc(event.end), "timeZone": "UTC"});
        }
    }
    if let Some(billable) = event.billable {
        body["colorId"] = json!(if billable { "9" } else { "11" });
    }
    body
}

fn events_url(calendar_id: &str) -> String {
    format!(
        "{CALENDAR_API}/calendars/{}/events",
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
    let bytes = serde_json::to_vec(&payload)?;
    let url = events_url(calendar_id);
    let reply = net::send_with_retry(app, || {
        http::Request::post(url.clone())
            .header("authorization", format!("Bearer {access_token}"))
            .body("application/json", bytes.clone())
    })
    .await?;
    if reply.status != 200 && reply.status != 201 {
        return Err(api_error(reply.status));
    }
    let data: Value = reply.json()?;
    net::json_text(&data, "id")
        .ok_or_else(|| bad_reply("Google did not send an event id.", "google_failed"))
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
    let url = format!("{}/{}", events_url(calendar_id), net::path_part(event_id));
    let reply = net::send_with_retry(app, || {
        http::Request::new(http::Method::PUT, url.clone())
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
    let url = format!("{}/{}", events_url(calendar_id), net::path_part(event_id));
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
