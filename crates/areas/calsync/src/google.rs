//! Google Calendar: OAuth, events and the REST calls of the old `google_calendar_connector` and
//! `google_calendar`.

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
    let request =
        http::Request::get(USERINFO_URL).header("authorization", format!("Bearer {access_token}"));
    let reply = app.send(request).await.ok()?;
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
    let request =
        http::Request::post(TOKEN_URL).body("application/x-www-form-urlencoded", body.into_bytes());
    let reply = app.send(request).await?;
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

pub async fn refresh(
    app: &App,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<(String, Instant)> {
    let body = net::form(&[
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ]);
    let request =
        http::Request::post(TOKEN_URL).body("application/x-www-form-urlencoded", body.into_bytes());
    let reply = app.send(request).await?;
    if reply.status != 200 {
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
    Ok((access, expires_from(app, &data)))
}

/// Best effort: tells Google that the connection is over.
pub async fn revoke(app: &App, token: &str) {
    if token.is_empty() {
        return;
    }
    let url = format!("{REVOKE_URL}?token={}", net::encode(token));
    let _ = app.send(http::Request::post(url)).await;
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
    let url = format!("{CALENDAR_API}/users/me/calendarList");
    let reply = app
        .send(http::Request::get(url).header("authorization", format!("Bearer {access_token}")))
        .await?;
    if reply.status != 200 {
        return Err(bad_reply(
            &format!("Google returned HTTP {}.", reply.status),
            "google_failed",
        ));
    }
    let data: Value = reply.json()?;
    let items = data
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let calendars: Vec<CalendarChoice> = items
        .iter()
        .map(|cal| CalendarChoice {
            id: net::json_text(cal, "id").unwrap_or_else(|| "primary".to_owned()),
            name: net::json_text(cal, "summary").unwrap_or_else(|| "Primary Calendar".to_owned()),
            primary: cal.get("primary").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect();
    Ok((
        format!("Connected ({} calendars)", calendars.len()),
        calendars,
    ))
}

pub async fn fetch_events(
    app: &App,
    access_token: &str,
    calendar_id: &str,
    time_min: Instant,
    time_max: Instant,
) -> Result<Vec<FetchedEvent>> {
    let query = net::form(&[
        ("timeMin", &rules::iso_utc(time_min)),
        ("timeMax", &rules::iso_utc(time_max)),
        ("singleEvents", "true"),
        ("orderBy", "startTime"),
        ("maxResults", "100"),
    ]);
    let url = format!(
        "{CALENDAR_API}/calendars/{}/events?{query}",
        net::path_part(calendar_id)
    );
    let reply = app
        .send(http::Request::get(url).header("authorization", format!("Bearer {access_token}")))
        .await?;
    if reply.status != 200 {
        return Err(bad_reply(
            &format!("Google returned HTTP {}.", reply.status),
            "google_failed",
        ));
    }
    let data: Value = reply.json()?;
    let items = data
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in items {
        let Some(id) = net::json_text(&item, "id") else {
            continue;
        };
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
            let (Some(start), Some(end)) =
                (rules::parse_instant(s, None), rules::parse_instant(e, None))
            else {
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
            // The old connector skipped events without a dateTime.
            continue;
        };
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
    let request = http::Request::post(events_url(calendar_id))
        .header("authorization", format!("Bearer {access_token}"))
        .json(&payload)?;
    let reply = app.send(request).await?;
    if reply.status != 200 && reply.status != 201 {
        return Err(bad_reply(
            &format!("Google returned HTTP {}.", reply.status),
            "google_failed",
        ));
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
    let url = format!("{}/{}", events_url(calendar_id), net::path_part(event_id));
    let request = http::Request::new(http::Method::PUT, url)
        .header("authorization", format!("Bearer {access_token}"))
        .json(&payload)?;
    let reply = app.send(request).await?;
    if reply.status != 200 && reply.status != 201 {
        return Err(bad_reply(
            &format!("Google returned HTTP {}.", reply.status),
            "google_failed",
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
            &format!("Google returned HTTP {}.", reply.status),
            "google_failed",
        ));
    }
    Ok(())
}
