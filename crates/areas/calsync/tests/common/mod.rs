#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use twb_core::axum::Router;
use twb_core::axum::body::Body;
use twb_core::axum::extract::{Request, State};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

pub const INTEGRATIONS: &str = "/api/v1/calendar-integrations";
pub const PROPOSALS: &str = "/api/v1/calendar-proposals";

pub async fn app() -> TestApp {
    TestApp::new(vec![
        twb_settings::area(),
        twb_time::area(),
        twb_calsync::area(),
    ])
    .await
}

pub async fn set_setting(app: &TestApp, key: &str, value: &str) {
    let key = key.to_owned();
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

pub fn merge(mut base: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        base[key] = value;
    }
    base
}

// ---------------------------------------------------------------- stand-in server

#[derive(Debug, Clone)]
pub struct Call {
    pub method: String,
    pub path: String,
    pub query: String,
    pub auth: Option<String>,
    pub prefer: Option<String>,
    pub content_type: Option<String>,
    pub depth: Option<String>,
    pub accept: Option<String>,
    pub body: String,
}

impl Call {
    pub fn q(&self) -> BTreeMap<String, String> {
        parse_pairs(&self.query)
    }
    pub fn form(&self) -> BTreeMap<String, String> {
        parse_pairs(&self.body)
    }
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

fn decode_component(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let Ok(v) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_pairs(text: &str) -> BTreeMap<String, String> {
    text.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode_component(k), decode_component(v))
        })
        .collect()
}

#[derive(Default)]
pub struct Mock {
    pub calls: Vec<Call>,
    pub rejected: Vec<String>,
    pub ics: String,
    pub slow_ms: u64,
    // Google
    pub google_calendars_pages: Vec<Vec<Value>>,
    pub google_pages: Vec<Vec<Value>>,
    pub google_sync_pages: Vec<Vec<Value>>,
    pub google_events: Vec<Value>,
    pub google_token: String,
    pub google_gone: bool,
    pub google_unauthorized_once: bool,
    pub google_forbidden: bool,
    pub google_404_events: bool,
    pub google_409_create: bool,
    pub google_rate_once: bool,
    pub google_500_once: bool,
    pub google_cut_off_once: bool,
    pub google_refresh_rotates: bool,
    pub google_refresh_revoked: bool,
    pub google_refreshes: i64,
    pub google_creates: i64,
    pub google_created_events: Vec<Value>,
    // Microsoft Graph
    pub outlook_calendars_pages: Vec<Vec<Value>>,
    pub outlook_pages: Vec<Vec<Value>>,
    pub outlook_delta_pages: Vec<Vec<Value>>,
    pub outlook_events: Vec<Value>,
    pub outlook_delta_link: String,
    pub outlook_gone: bool,
    pub outlook_unauthorized_once: bool,
    pub outlook_forbidden: bool,
    pub outlook_404: bool,
    pub outlook_409_create: bool,
    pub outlook_rate_once: bool,
    pub outlook_500_once: bool,
    pub outlook_cut_off_once: bool,
    pub outlook_refresh_rotates: bool,
    pub outlook_refresh_revoked: bool,
    pub outlook_refreshes: i64,
    pub outlook_creates: i64,
    pub outlook_created_events: Vec<Value>,
    pub messages: Vec<Value>,
    // CalDAV
    pub redirect_put_once: bool,
    pub caldav_error: bool,
    pub caldav_rate_once: bool,
}

impl Mock {
    pub fn count(&self, method: &str, path_has: &str) -> usize {
        self.calls
            .iter()
            .filter(|c| c.method == method && c.path.contains(path_has))
            .count()
    }

    pub fn find(&self, method: &str, path_has: &str) -> Option<&Call> {
        self.calls
            .iter()
            .find(|c| c.method == method && c.path.contains(path_has))
    }

    pub fn all(&self, method: &str, path_has: &str) -> Vec<&Call> {
        self.calls
            .iter()
            .filter(|c| c.method == method && c.path.contains(path_has))
            .collect()
    }

    fn reject(&mut self, why: String) -> Response {
        self.rejected.push(why);
        json_reply(
            400,
            json!({"error": "stand_in_refused", "error_description": "The stand-in server refused the request."}),
        )
    }
}

pub fn assert_clean(mock: &Arc<Mutex<Mock>>) {
    let m = mock.lock().expect("mock");
    assert!(
        m.rejected.is_empty(),
        "the stand-in refused requests: {:#?}",
        m.rejected
    );
}

pub fn reply(status: u16, content_type: &str, body: impl Into<String>) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).expect("status"))
        .header("content-type", content_type)
        .body(Body::from(body.into()))
        .expect("response")
}

pub fn reply_with(
    status: u16,
    content_type: &str,
    body: impl Into<String>,
    header: (&str, &str),
) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).expect("status"))
        .header("content-type", content_type)
        .header(header.0, header.1)
        .body(Body::from(body.into()))
        .expect("response")
}

pub fn json_reply(status: u16, value: Value) -> Response {
    reply(status, "application/json", value.to_string())
}

pub fn google_error(status: u16, reason: &str, message: &str) -> Response {
    json_reply(
        status,
        json!({
            "error": {
                "code": status,
                "message": message,
                "errors": [{"domain": "global", "reason": reason, "message": message}],
                "status": match status { 400 => "INVALID_ARGUMENT", 401 => "UNAUTHENTICATED", 403 => "PERMISSION_DENIED", 404 => "NOT_FOUND", 409 => "ALREADY_EXISTS", 410 => "GONE", 429 => "RESOURCE_EXHAUSTED", _ => "INTERNAL" }
            }
        }),
    )
}

pub fn graph_error(status: u16, code: &str, message: &str) -> Response {
    json_reply(
        status,
        json!({
            "error": {
                "code": code,
                "message": message,
                "innerError": {"date": "2026-12-26T10:00:00", "request-id": "example-request-id", "client-request-id": "example-client-request-id"}
            }
        }),
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub async fn stand_in(app: &TestApp, mock: Arc<Mutex<Mock>>) {
    let router = Router::new().fallback(stand_in_handler).with_state(mock);
    let _ = app.stand_in(router).await;
}

async fn stand_in_handler(State(state): State<Arc<Mutex<Mock>>>, request: Request) -> Response {
    let slow = { state.lock().expect("mock").slow_ms };
    if slow > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(slow)).await;
    }
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or("").to_owned();
    let auth = header_of(&request, "authorization");
    let prefer = header_of(&request, "prefer");
    let content_type = header_of(&request, "content-type");
    let depth = header_of(&request, "depth");
    let accept = header_of(&request, "accept");
    let (_parts, body) = request.into_parts();
    let bytes = twb_core::axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let call = Call {
        method,
        path,
        query,
        auth,
        prefer,
        content_type,
        depth,
        accept,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    };
    let mut m = state.lock().expect("mock");
    m.calls.push(call.clone());
    dispatch(&mut m, &call)
}

fn header_of(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

fn dispatch(m: &mut Mock, c: &Call) -> Response {
    let method = c.method.as_str();
    let path = c.path.as_str();
    if method == "POST" && path == "/token" {
        return google_token(m, c);
    }
    if method == "POST" && path == "/revoke" {
        return google_revoke(m, c);
    }
    if method == "GET" && path == "/v1/userinfo" {
        return google_userinfo(m, c);
    }
    if path.ends_with("/oauth2/v2.0/token") && method == "POST" {
        return microsoft_token(m, c);
    }
    if path.starts_with("/calendar/v3/") {
        return google_calendar(m, c);
    }
    if path.starts_with("/v1.0/") {
        return graph(m, c);
    }
    if path.starts_with("/dav") || path == "/.well-known/caldav" {
        return caldav(m, c);
    }
    if method == "GET" && path == "/feed.ics" {
        return feed(m, c);
    }
    m.reject(format!("no route for {method} {path}?{}", c.query))
}

// ---------------------------------------------------------------- Google OAuth

fn google_token(m: &mut Mock, c: &Call) -> Response {
    if c.content_type.as_deref() != Some("application/x-www-form-urlencoded") {
        return m.reject("Google token: wrong content type".to_owned());
    }
    let f = c.form();
    let allowed = [
        "client_id",
        "client_secret",
        "grant_type",
        "code",
        "redirect_uri",
        "refresh_token",
    ];
    if let Some(bad) = f.keys().find(|k| !allowed.contains(&k.as_str())) {
        return m.reject(format!("Google token: unknown field {bad}"));
    }
    for need in ["client_id", "client_secret", "grant_type"] {
        if f.get(need).is_none_or(|v| v.is_empty()) {
            return m.reject(format!("Google token: missing {need}"));
        }
    }
    match f.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            for need in ["code", "redirect_uri"] {
                if f.get(need).is_none_or(|v| v.is_empty()) {
                    return m.reject(format!("Google token: missing {need}"));
                }
            }
            if f.contains_key("refresh_token") {
                return m.reject(
                    "Google token: refresh_token in an authorization_code grant".to_owned(),
                );
            }
            if !f["redirect_uri"].ends_with("/api/v1/calendar-integrations/google/callback") {
                return m.reject(format!(
                    "Google token: wrong redirect_uri {}",
                    f["redirect_uri"]
                ));
            }
            json_reply(
                200,
                json!({"access_token": "ga1", "refresh_token": "gr1", "expires_in": 3600, "token_type": "Bearer"}),
            )
        }
        Some("refresh_token") => {
            if f.get("refresh_token").is_none_or(|v| v.is_empty()) {
                return m.reject("Google token: missing refresh_token".to_owned());
            }
            for banned in ["code", "redirect_uri"] {
                if f.contains_key(banned) {
                    return m.reject(format!("Google token: {banned} in a refresh grant"));
                }
            }
            m.google_refreshes += 1;
            if m.google_refresh_revoked {
                return json_reply(
                    400,
                    json!({"error": "invalid_grant", "error_description": "Token has been expired or revoked."}),
                );
            }
            let n = m.google_refreshes;
            let mut body = json!({"access_token": format!("ga-refreshed-{n}"), "expires_in": 3600, "token_type": "Bearer"});
            if m.google_refresh_rotates {
                body["refresh_token"] = json!(format!("gr-rotated-{n}"));
            }
            json_reply(200, body)
        }
        other => m.reject(format!("Google token: wrong grant_type {other:?}")),
    }
}

fn google_revoke(m: &mut Mock, c: &Call) -> Response {
    let q = c.q();
    let f = c.form();
    let token = q
        .get("token")
        .or_else(|| f.get("token"))
        .cloned()
        .unwrap_or_default();
    if token.is_empty() {
        return m.reject("Google revoke: token missing".to_owned());
    }
    json_reply(200, json!({}))
}

fn google_userinfo(m: &mut Mock, c: &Call) -> Response {
    match c.auth.as_deref() {
        Some(a) if a.starts_with("Bearer ") && a.len() > 7 => json_reply(
            200,
            json!({"email": "synced@example.test", "email_verified": true}),
        ),
        _ => m.reject("userinfo: missing Bearer token".to_owned()),
    }
}

// ---------------------------------------------------------------- Microsoft OAuth

fn microsoft_token(m: &mut Mock, c: &Call) -> Response {
    if c.content_type.as_deref() != Some("application/x-www-form-urlencoded") {
        return m.reject("Microsoft token: wrong content type".to_owned());
    }
    let tenant = c.path.split('/').nth(1).unwrap_or("");
    if tenant.is_empty() {
        return m.reject("Microsoft token: no tenant in the path".to_owned());
    }
    let f = c.form();
    let allowed = [
        "client_id",
        "client_secret",
        "grant_type",
        "code",
        "redirect_uri",
        "scope",
        "refresh_token",
        "code_verifier",
    ];
    if let Some(bad) = f.keys().find(|k| !allowed.contains(&k.as_str())) {
        return m.reject(format!("Microsoft token: unknown field {bad}"));
    }
    for need in ["client_id", "client_secret", "grant_type"] {
        if f.get(need).is_none_or(|v| v.is_empty()) {
            return m.reject(format!("Microsoft token: missing {need}"));
        }
    }
    let known_scopes = [
        "Calendars.ReadWrite",
        "offline_access",
        "User.Read",
        "Mail.Read",
    ];
    if let Some(scope) = f.get("scope") {
        for part in scope.split(' ').filter(|s| !s.is_empty()) {
            if !known_scopes.contains(&part) {
                return m.reject(format!("Microsoft token: unknown scope {part}"));
            }
        }
    }
    match f.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            for need in ["code", "redirect_uri", "code_verifier"] {
                if f.get(need).is_none_or(|v| v.is_empty()) {
                    return m.reject(format!("Microsoft token: missing {need}"));
                }
            }
            let verifier = &f["code_verifier"];
            if verifier.len() < 43
                || verifier.len() > 128
                || !verifier
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~'))
            {
                return m.reject(format!("Microsoft token: bad code_verifier {verifier}"));
            }
            let redirect = &f["redirect_uri"];
            let calendar_redirect =
                redirect.ends_with("/api/v1/calendar-integrations/outlook/callback");
            let mail_redirect = !f.contains_key("scope") && redirect.ends_with("/callback");
            if !calendar_redirect && !mail_redirect {
                return m.reject(format!("Microsoft token: wrong redirect_uri {redirect}"));
            }
            if f.get("scope")
                .is_some_and(|s| s.contains("Calendars.ReadWrite"))
                && f.get("scope").is_none_or(|s| !s.contains("offline_access"))
            {
                return m
                    .reject("Microsoft token: calendar scope without offline_access".to_owned());
            }
            json_reply(
                200,
                json!({"access_token": "oa1", "refresh_token": "or1", "expires_in": 3600, "token_type": "Bearer"}),
            )
        }
        Some("refresh_token") => {
            if f.get("refresh_token").is_none_or(|v| v.is_empty()) {
                return m.reject("Microsoft token: missing refresh_token".to_owned());
            }
            for banned in ["code", "redirect_uri", "code_verifier"] {
                if f.contains_key(banned) {
                    return m.reject(format!("Microsoft token: {banned} in a refresh grant"));
                }
            }
            m.outlook_refreshes += 1;
            if m.outlook_refresh_revoked {
                return json_reply(
                    400,
                    json!({"error": "invalid_grant", "error_description": "AADSTS700082: The refresh token has expired due to inactivity.", "error_codes": [700082]}),
                );
            }
            let n = m.outlook_refreshes;
            let refresh = if m.outlook_refresh_rotates {
                format!("or-refreshed-{n}")
            } else {
                "or-refreshed".to_owned()
            };
            json_reply(
                200,
                json!({"access_token": format!("oa-refreshed-{n}"), "refresh_token": refresh, "expires_in": 3600, "token_type": "Bearer"}),
            )
        }
        other => m.reject(format!("Microsoft token: wrong grant_type {other:?}")),
    }
}

// ---------------------------------------------------------------- Google Calendar

fn google_bearer(m: &mut Mock, c: &Call, what: &str) -> Option<Response> {
    match c.auth.as_deref() {
        Some(a) if a.starts_with("Bearer ") && a.len() > 7 => None,
        _ => Some(m.reject(format!("{what}: missing Bearer token"))),
    }
}

fn google_calendar(m: &mut Mock, c: &Call) -> Response {
    let method = c.method.as_str();
    let path = c.path.as_str();
    if method == "GET" && path == "/calendar/v3/users/me/calendarList" {
        if let Some(err) = google_bearer(m, c, "calendarList") {
            return err;
        }
        let q = c.q();
        if let Some(bad) = q
            .keys()
            .find(|k| !matches!(k.as_str(), "maxResults" | "pageToken"))
        {
            return m.reject(format!("calendarList: unknown query {bad}"));
        }
        if let Some(max) = q.get("maxResults")
            && !max.parse::<i64>().is_ok_and(|n| (1..=250).contains(&n))
        {
            return m.reject(format!("calendarList: bad maxResults {max}"));
        }
        let pages = if m.google_calendars_pages.is_empty() {
            vec![vec![
                json!({"id": "primary", "summary": "Primary", "primary": true}),
            ]]
        } else {
            m.google_calendars_pages.clone()
        };
        let idx = page_index(&q, "pageToken", "gcp-").unwrap_or(0);
        let Some(page) = pages.get(idx) else {
            return m.reject(format!("calendarList: unknown page token index {idx}"));
        };
        let mut body = json!({"items": page});
        if idx + 1 < pages.len() {
            body["nextPageToken"] = json!(format!("gcp-{}", idx + 1));
        }
        return json_reply(200, body);
    }
    if let Some(rest) = path.strip_prefix("/calendar/v3/calendars/") {
        let Some((cal, tail)) = rest.split_once('/') else {
            return m.reject(format!("Google: bad calendar path {path}"));
        };
        if cal.is_empty() {
            return m.reject(format!("Google: empty calendar id in {path}"));
        }
        if let Some(err) = google_bearer(m, c, "Google events") {
            return err;
        }
        if tail == "events" {
            return match method {
                "GET" => google_events_list(m, c),
                "POST" => google_event_create(m, c, cal),
                _ => m.reject(format!("Google events: method {method} not allowed")),
            };
        }
        if let Some(id) = tail.strip_prefix("events/") {
            if id.is_empty() {
                return m.reject("Google event: empty event id".to_owned());
            }
            if !c.query.is_empty() {
                return m.reject(format!("Google event: unexpected query {}", c.query));
            }
            return match method {
                "PUT" => {
                    if let Some(bad) = validate_google_event(&c.json(), false) {
                        return m.reject(format!("Google update: {bad}"));
                    }
                    json_reply(200, json!({"id": id}))
                }
                "DELETE" => reply(204, "text/plain", ""),
                _ => m.reject(format!("Google event: method {method} not allowed")),
            };
        }
    }
    m.reject(format!("Google: no route for {method} {path}?{}", c.query))
}

fn google_events_list(m: &mut Mock, c: &Call) -> Response {
    let q = c.q();
    let allowed = [
        "timeMin",
        "timeMax",
        "singleEvents",
        "orderBy",
        "maxResults",
        "pageToken",
        "syncToken",
    ];
    if let Some(bad) = q.keys().find(|k| !allowed.contains(&k.as_str())) {
        return m.reject(format!("Google events list: unknown query {bad}"));
    }
    if let Some(max) = q.get("maxResults")
        && !max.parse::<i64>().is_ok_and(|n| (1..=2500).contains(&n))
    {
        return m.reject(format!("Google events list: bad maxResults {max}"));
    }
    let incremental = q.contains_key("syncToken");
    if incremental {
        for banned in [
            "iCalUID",
            "orderBy",
            "privateExtendedProperty",
            "q",
            "sharedExtendedProperty",
            "timeMin",
            "timeMax",
            "updatedMin",
        ] {
            if q.contains_key(banned) {
                return m.reject(format!(
                    "Google events list: {banned} cannot be combined with syncToken"
                ));
            }
        }
        if q.get("singleEvents").map(String::as_str) != Some("true") {
            return m.reject("Google events list: syncToken needs singleEvents=true".to_owned());
        }
        if q.get("syncToken").is_none_or(|t| t.is_empty()) {
            return m.reject("Google events list: empty syncToken".to_owned());
        }
    } else {
        for need in ["timeMin", "timeMax"] {
            let Some(value) = q.get(need) else {
                return m.reject(format!("Google events list: missing {need}"));
            };
            if value.parse::<twb_core::Instant>().is_err() {
                return m.reject(format!(
                    "Google events list: {need} is not RFC 3339 ({value})"
                ));
            }
        }
        if q.get("timeMin") >= q.get("timeMax") {
            return m.reject("Google events list: timeMin must be smaller than timeMax".to_owned());
        }
        if q.get("singleEvents").map(String::as_str) != Some("true") {
            return m.reject("Google events list: singleEvents must be true".to_owned());
        }
        if let Some(order) = q.get("orderBy")
            && order != "startTime"
        {
            return m.reject(format!("Google events list: bad orderBy {order}"));
        }
    }
    if m.google_rate_once {
        m.google_rate_once = false;
        let body = json!({"error": {"code": 429, "message": "Rate Limit Exceeded", "errors": [{"domain": "global", "reason": "rateLimitExceeded", "message": "Rate Limit Exceeded"}], "status": "RESOURCE_EXHAUSTED"}}).to_string();
        return reply_with(429, "application/json", body, ("retry-after", "1"));
    }
    if m.google_500_once {
        m.google_500_once = false;
        return google_error(500, "backendError", "Backend Error");
    }
    if m.google_unauthorized_once {
        m.google_unauthorized_once = false;
        return google_error(401, "authError", "Invalid Credentials");
    }
    if m.google_cut_off_once {
        m.google_cut_off_once = false;
        return reply(200, "application/json", "{\"items\": [{\"id\": \"cut");
    }
    if m.google_forbidden {
        return google_error(403, "forbidden", "The caller does not have permission");
    }
    if m.google_404_events {
        return google_error(404, "notFound", "Not Found");
    }
    if incremental && m.google_gone {
        return google_error(
            410,
            "fullSyncRequired",
            "Sync token is no longer valid, a full sync is required.",
        );
    }
    let pages: Vec<Vec<Value>> = if incremental && !m.google_sync_pages.is_empty() {
        m.google_sync_pages.clone()
    } else if !m.google_pages.is_empty() {
        m.google_pages.clone()
    } else if !m.google_events.is_empty() {
        vec![m.google_events.clone()]
    } else {
        vec![vec![]]
    };
    google_page_body(m, &q, &pages, incremental)
}

fn google_page_body(
    m: &mut Mock,
    q: &BTreeMap<String, String>,
    pages: &[Vec<Value>],
    _incremental: bool,
) -> Response {
    let idx = page_index(q, "pageToken", "gp-").unwrap_or(0);
    let Some(page) = pages.get(idx) else {
        return m.reject(format!(
            "Google events list: unknown page token index {idx}"
        ));
    };
    let mut body = json!({"kind": "calendar#events", "items": page});
    if idx + 1 < pages.len() {
        body["nextPageToken"] = json!(format!("gp-{}", idx + 1));
    } else {
        let token = if m.google_token.is_empty() {
            "gsync-1"
        } else {
            m.google_token.as_str()
        };
        body["nextSyncToken"] = json!(token);
    }
    json_reply(200, body)
}

fn validate_google_event(value: &Value, creating: bool) -> Option<String> {
    let Some(obj) = value.as_object() else {
        return Some("body is not a JSON object".to_owned());
    };
    let allowed = [
        "summary",
        "description",
        "location",
        "start",
        "end",
        "colorId",
    ];
    if let Some(bad) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Some(format!("unknown field {bad}"));
    }
    if creating && obj.get("summary").is_none() {
        return Some("missing summary".to_owned());
    }
    for (key, value) in obj {
        match key.as_str() {
            "summary" | "description" | "location" => {
                if !value.is_string() {
                    return Some(format!("{key} must be a string"));
                }
            }
            "colorId" => {
                if !value.is_string() {
                    return Some("colorId must be a string".to_owned());
                }
            }
            "start" | "end" => {
                let Some(part) = value.as_object() else {
                    return Some(format!("{key} must be an object"));
                };
                let has_date = part.get("date").is_some();
                let has_time = part.get("dateTime").is_some();
                if has_date == has_time {
                    return Some(format!("{key} needs exactly one of date or dateTime"));
                }
                if has_date {
                    let date = part["date"].as_str().unwrap_or("");
                    if date.len() != 10 || twb_core::Date::parse(date).is_err() {
                        return Some(format!("{key}.date is not YYYY-MM-DD"));
                    }
                } else {
                    let text = part["dateTime"].as_str();
                    if text.is_none_or(|t| twb_core::Instant::parse(t).is_err()) {
                        return Some(format!("{key}.dateTime is not RFC 3339"));
                    }
                    if let Some(tz) = part.get("timeZone")
                        && !tz.is_string()
                    {
                        return Some(format!("{key}.timeZone must be a string"));
                    }
                }
                if let Some(bad) = part
                    .keys()
                    .find(|k| !matches!(k.as_str(), "date" | "dateTime" | "timeZone"))
                {
                    return Some(format!("{key}: unknown field {bad}"));
                }
            }
            _ => {}
        }
    }
    None
}

fn google_event_create(m: &mut Mock, c: &Call, _calendar: &str) -> Response {
    if c.content_type.as_deref() != Some("application/json") {
        return m.reject("Google insert: content type is not application/json".to_owned());
    }
    if !c.query.is_empty() {
        return m.reject(format!("Google insert: unexpected query {}", c.query));
    }
    let value = c.json();
    if let Some(bad) = validate_google_event(&value, true) {
        return m.reject(format!("Google insert: {bad}"));
    }
    if m.google_409_create {
        return google_error(409, "duplicate", "The requested identifier already exists.");
    }
    m.google_creates += 1;
    let id = format!("ge-{}", m.google_creates);
    let mut saved = value.clone();
    saved["id"] = json!(id);
    saved["status"] = json!("confirmed");
    m.google_created_events.push(saved.clone());
    json_reply(201, saved)
}

// ---------------------------------------------------------------- Microsoft Graph

fn graph_events_path(path: &str) -> bool {
    (path == "/v1.0/me/calendar/events")
        || (path.starts_with("/v1.0/me/calendars/")
            && path.ends_with("/events")
            && path.matches('/').count() == 5)
}

fn graph_event_id_path(path: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix("/v1.0/me/calendar/events/")
        && !rest.is_empty()
        && !rest.contains('/')
    {
        return Some(rest.to_owned());
    }
    if let Some(rest) = path.strip_prefix("/v1.0/me/calendars/")
        && let Some((id, tail)) = rest.split_once("/events/")
        && !id.is_empty()
        && !tail.is_empty()
        && !tail.contains('/')
    {
        return Some(tail.to_owned());
    }
    None
}

fn graph(m: &mut Mock, c: &Call) -> Response {
    let method = c.method.as_str();
    let path = c.path.as_str();
    match (method, path) {
        ("GET", "/v1.0/me") => match c.auth.as_deref() {
            Some(a) if a.starts_with("Bearer ") => json_reply(
                200,
                json!({"mail": "outlook@example.test", "userPrincipalName": "outlook@example.test"}),
            ),
            _ => m.reject("Graph /me: missing Bearer token".to_owned()),
        },
        ("GET", "/v1.0/me/calendars") => graph_calendars(m, c),
        ("GET", "/v1.0/me/messages") => graph_messages(m, c),
        ("GET", p) if p.ends_with("/calendarView/delta") && valid_delta_path(p) => {
            graph_delta(m, c)
        }
        ("POST", p) if graph_events_path(p) => graph_create(m, c),
        ("PATCH" | "DELETE", p) if graph_event_id_path(p).is_some() => graph_update_delete(m, c),
        _ => m.reject(format!("Graph: no route for {method} {path}?{}", c.query)),
    }
}

fn valid_delta_path(path: &str) -> bool {
    path == "/v1.0/me/calendar/calendarView/delta"
        || (path.starts_with("/v1.0/me/calendars/")
            && path.ends_with("/calendarView/delta")
            && path.matches('/').count() == 6)
}

fn graph_calendars(m: &mut Mock, c: &Call) -> Response {
    if !c.auth.as_deref().is_some_and(|a| a.starts_with("Bearer ")) {
        return m.reject("Graph calendars: missing Bearer token".to_owned());
    }
    let q = c.q();
    if let Some(bad) = q
        .keys()
        .find(|k| !matches!(k.as_str(), "$skiptoken" | "$top"))
    {
        return m.reject(format!("Graph calendars: unknown query {bad}"));
    }
    let pages = if m.outlook_calendars_pages.is_empty() {
        vec![vec![
            json!({"id": "cal1", "name": "Primary", "isDefaultCalendar": true}),
        ]]
    } else {
        m.outlook_calendars_pages.clone()
    };
    let idx = page_index(&q, "$skiptoken", "gcp-").unwrap_or(0);
    let Some(page) = pages.get(idx) else {
        return m.reject(format!("Graph calendars: unknown page index {idx}"));
    };
    let mut body = json!({"value": page});
    if idx + 1 < pages.len() {
        body["@odata.nextLink"] = json!(format!(
            "https://graph.microsoft.com/v1.0/me/calendars?$skiptoken=gcp-{}",
            idx + 1
        ));
    }
    json_reply(200, body)
}

fn graph_delta(m: &mut Mock, c: &Call) -> Response {
    if !c.auth.as_deref().is_some_and(|a| a.starts_with("Bearer ")) {
        return m.reject("Graph delta: missing Bearer token".to_owned());
    }
    if let Some(prefer) = &c.prefer
        && !prefer.split(',').any(|p| {
            p.trim().starts_with("odata.maxpagesize=")
                && p.trim()["odata.maxpagesize=".len()..]
                    .parse::<u32>()
                    .is_ok()
        })
    {
        return m.reject(format!("Graph delta: bad Prefer header {prefer}"));
    }
    let q = c.q();
    let allowed = ["startDateTime", "endDateTime", "$skiptoken", "$deltatoken"];
    if let Some(bad) = q.keys().find(|k| !allowed.contains(&k.as_str())) {
        return m.reject(format!("Graph delta: unknown query {bad}"));
    }
    let has_delta = q.contains_key("$deltatoken");
    let has_skip = q.contains_key("$skiptoken");
    if (has_delta || has_skip) && (q.contains_key("startDateTime") || q.contains_key("endDateTime"))
    {
        return m.reject("Graph delta: startDateTime/endDateTime with a token".to_owned());
    }
    if !has_delta && !has_skip {
        for need in ["startDateTime", "endDateTime"] {
            let Some(value) = q.get(need) else {
                return m.reject(format!("Graph delta: missing {need}"));
            };
            if twb_core::Instant::parse(value).is_err() {
                return m.reject(format!(
                    "Graph delta: {need} is not ISO 8601 with an offset ({value})"
                ));
            }
        }
    }
    if m.outlook_rate_once {
        m.outlook_rate_once = false;
        return graph_retry_reply(429, "ApplicationThrottled", "Too many requests");
    }
    if m.outlook_500_once {
        m.outlook_500_once = false;
        return graph_error(500, "InternalServerError", "Internal server error");
    }
    if m.outlook_unauthorized_once {
        m.outlook_unauthorized_once = false;
        return graph_error(
            401,
            "InvalidAuthenticationToken",
            "Access token has expired or is not yet valid.",
        );
    }
    if m.outlook_cut_off_once {
        m.outlook_cut_off_once = false;
        return reply(200, "application/json", "{\"value\": [{\"id\": \"cut");
    }
    if m.outlook_forbidden {
        return graph_error(
            403,
            "ErrorAccessDenied",
            "Access is denied. Check credentials and try again.",
        );
    }
    if m.outlook_404 {
        return graph_error(
            404,
            "ErrorItemNotFound",
            "The specified object was not found in the store.",
        );
    }
    if has_delta && m.outlook_gone {
        return graph_error(
            410,
            "SyncStateNotFound",
            "The sync state generation is not found; the delta token has expired.",
        );
    }
    let delta_round = has_delta || q.get("$skiptoken").is_some_and(|t| t.starts_with("ddp-"));
    let pages = if delta_round && !m.outlook_delta_pages.is_empty() {
        m.outlook_delta_pages.clone()
    } else if !m.outlook_pages.is_empty() {
        m.outlook_pages.clone()
    } else if !m.outlook_events.is_empty() {
        vec![m.outlook_events.clone()]
    } else {
        vec![vec![]]
    };
    let idx = if delta_round {
        page_index(&q, "$skiptoken", "ddp-")
    } else {
        page_index(&q, "$skiptoken", "dp-")
    }
    .unwrap_or(0);
    let Some(page) = pages.get(idx) else {
        return m.reject(format!("Graph delta: unknown page index {idx}"));
    };
    let base_path = c.path.as_str();
    let prefix = if delta_round { "ddp-" } else { "dp-" };
    let mut body = json!({
        "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#Collection(event)",
        "value": page
    });
    if idx + 1 < pages.len() {
        body["@odata.nextLink"] = json!(format!(
            "https://graph.microsoft.com{base_path}?$skiptoken={prefix}{}",
            idx + 1
        ));
    } else {
        let token = if m.outlook_delta_link.is_empty() {
            "delta-1"
        } else {
            m.outlook_delta_link.as_str()
        };
        body["@odata.deltaLink"] = json!(format!(
            "https://graph.microsoft.com{base_path}?$deltatoken={token}"
        ));
    }
    json_reply(200, body)
}

fn graph_retry_reply(status: u16, code: &str, message: &str) -> Response {
    let body = json!({"error": {"code": code, "message": message, "innerError": {"date": "2026-12-26T10:00:00", "request-id": "example-request-id"}}}).to_string();
    reply_with(status, "application/json", body, ("retry-after", "1"))
}

fn validate_graph_event(value: &Value) -> Option<String> {
    let Some(obj) = value.as_object() else {
        return Some("body is not a JSON object".to_owned());
    };
    let allowed = ["subject", "body", "start", "end", "isAllDay", "location"];
    if let Some(bad) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Some(format!("unknown field {bad}"));
    }
    if !obj.get("subject").is_some_and(Value::is_string) {
        return Some("subject must be a string".to_owned());
    }
    if let Some(body) = obj.get("body") {
        let Some(b) = body.as_object() else {
            return Some("body must be an object".to_owned());
        };
        if let Some(bad) = b
            .keys()
            .find(|k| !matches!(k.as_str(), "contentType" | "content"))
        {
            return Some(format!("body: unknown field {bad}"));
        }
        if !b.get("contentType").is_some_and(Value::is_string)
            || !b.get("content").is_some_and(Value::is_string)
        {
            return Some("body needs string contentType and content".to_owned());
        }
    }
    for key in ["start", "end"] {
        let Some(part) = obj.get(key).and_then(Value::as_object) else {
            return Some(format!("{key} must be an object"));
        };
        if let Some(bad) = part
            .keys()
            .find(|k| !matches!(k.as_str(), "dateTime" | "timeZone"))
        {
            return Some(format!("{key}: unknown field {bad}"));
        }
        if !part.get("dateTime").is_some_and(Value::is_string) {
            return Some(format!("{key}.dateTime must be a string"));
        }
        if !part.get("timeZone").is_some_and(Value::is_string) {
            return Some(format!("{key}.timeZone must be a string"));
        }
    }
    if let Some(all_day) = obj.get("isAllDay")
        && !all_day.is_boolean()
    {
        return Some("isAllDay must be a boolean".to_owned());
    }
    None
}

fn graph_create(m: &mut Mock, c: &Call) -> Response {
    if !c.auth.as_deref().is_some_and(|a| a.starts_with("Bearer ")) {
        return m.reject("Graph create: missing Bearer token".to_owned());
    }
    if c.content_type.as_deref() != Some("application/json") {
        return m.reject("Graph create: content type is not application/json".to_owned());
    }
    if !c.query.is_empty() {
        return m.reject(format!("Graph create: unexpected query {}", c.query));
    }
    let value = c.json();
    if let Some(bad) = validate_graph_event(&value) {
        return m.reject(format!("Graph create: {bad}"));
    }
    if m.outlook_409_create {
        return graph_error(
            409,
            "ErrorItemNotFound",
            "The specified object was not found in the store.",
        );
    }
    m.outlook_creates += 1;
    let id = format!("oe-{}", m.outlook_creates);
    let mut saved = value;
    saved["id"] = json!(id);
    m.outlook_created_events.push(saved.clone());
    json_reply(201, saved)
}

fn graph_update_delete(m: &mut Mock, c: &Call) -> Response {
    if !c.auth.as_deref().is_some_and(|a| a.starts_with("Bearer ")) {
        return m.reject("Graph event: missing Bearer token".to_owned());
    }
    if !c.query.is_empty() {
        return m.reject(format!("Graph event: unexpected query {}", c.query));
    }
    match c.method.as_str() {
        "PATCH" => {
            if c.content_type.as_deref() != Some("application/json") {
                return m.reject("Graph update: content type is not application/json".to_owned());
            }
            let value = c.json();
            if let Some(bad) = validate_graph_event(&value) {
                return m.reject(format!("Graph update: {bad}"));
            }
            json_reply(
                200,
                json!({"id": graph_event_id_path(&c.path).unwrap_or_default()}),
            )
        }
        "DELETE" => reply(204, "text/plain", ""),
        _ => m.reject("Graph event: wrong method".to_owned()),
    }
}

fn graph_messages(m: &mut Mock, c: &Call) -> Response {
    if !c.auth.as_deref().is_some_and(|a| a.starts_with("Bearer ")) {
        return m.reject("Graph messages: missing Bearer token".to_owned());
    }
    let q = c.q();
    if let Some(bad) = q
        .keys()
        .find(|k| !matches!(k.as_str(), "$top" | "$orderby" | "$select"))
    {
        return m.reject(format!("Graph messages: unknown query {bad}"));
    }
    if let Some(top) = q.get("$top")
        && !top.parse::<i64>().is_ok_and(|n| (1..=1000).contains(&n))
    {
        return m.reject(format!("Graph messages: bad $top {top}"));
    }
    if let Some(order) = q.get("$orderby")
        && !order.starts_with("receivedDateTime")
    {
        return m.reject(format!("Graph messages: bad $orderby {order}"));
    }
    let known = [
        "id",
        "conversationId",
        "subject",
        "bodyPreview",
        "from",
        "toRecipients",
        "receivedDateTime",
        "body",
    ];
    if let Some(select) = q.get("$select") {
        for part in select.split(',').map(str::trim) {
            if !known.contains(&part) {
                return m.reject(format!("Graph messages: unknown $select field {part}"));
            }
        }
    }
    json_reply(200, json!({"value": m.messages}))
}

// ---------------------------------------------------------------- CalDAV and ICS feed

fn caldav(m: &mut Mock, c: &Call) -> Response {
    let expected = twb_calsync::net::basic_auth("ann", "caldav-password");
    if c.auth.as_deref() != Some(expected.as_str()) {
        return m.reject(format!(
            "CalDAV: wrong or missing basic auth on {} {}",
            c.method, c.path
        ));
    }
    match c.method.as_str() {
        "PROPFIND" => caldav_propfind(m, c),
        "REPORT" => caldav_report(m, c),
        "PUT" => caldav_put(m, c),
        "DELETE" => {
            if c.path.starts_with("/dav/calendars/ann/work/") {
                reply(204, "text/plain", "")
            } else {
                m.reject(format!("CalDAV DELETE: unexpected path {}", c.path))
            }
        }
        _ => m.reject(format!("CalDAV: method {} not allowed", c.method)),
    }
}

fn caldav_propfind(m: &mut Mock, c: &Call) -> Response {
    if c.content_type
        .as_deref()
        .is_none_or(|t| !t.starts_with("application/xml"))
    {
        return m.reject("CalDAV PROPFIND: content type is not application/xml".to_owned());
    }
    let body = c.body.as_str();
    if !body.contains("propfind") {
        return m.reject("CalDAV PROPFIND: body is not a propfind".to_owned());
    }
    let depth = c.depth.as_deref();
    match c.path.as_str() {
        "/dav/" | "/dav" | "/.well-known/caldav" => {
            if depth != Some("0") {
                return m.reject(format!("CalDAV PROPFIND root: Depth {depth:?} is not 0"));
            }
            if !body.contains("current-user-principal") {
                return m.reject("CalDAV PROPFIND root: current-user-principal missing".to_owned());
            }
            reply(
                207,
                "application/xml; charset=utf-8",
                "<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/dav/</d:href><d:propstat><d:prop><d:current-user-principal><d:href>/dav/principals/ann/</d:href></d:current-user-principal></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>",
            )
        }
        "/dav/principals/ann/" => {
            if depth != Some("0") {
                return m.reject(format!(
                    "CalDAV PROPFIND principal: Depth {depth:?} is not 0"
                ));
            }
            if !body.contains("calendar-home-set") {
                return m.reject("CalDAV PROPFIND principal: calendar-home-set missing".to_owned());
            }
            reply(
                207,
                "application/xml; charset=utf-8",
                "<d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/dav/principals/ann/</d:href><d:propstat><d:prop><cs:calendar-home-set><d:href>/dav/calendars/ann/</d:href></cs:calendar-home-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>",
            )
        }
        "/dav/calendars/ann/" => {
            if depth != Some("1") {
                return m.reject(format!("CalDAV PROPFIND home: Depth {depth:?} is not 1"));
            }
            if !body.contains("displayname") || !body.contains("resourcetype") {
                return m
                    .reject("CalDAV PROPFIND home: displayname/resourcetype missing".to_owned());
            }
            reply(
                207,
                "application/xml; charset=utf-8",
                "<d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/dav/calendars/ann/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response><d:response><d:href>/dav/calendars/ann/work/</d:href><d:propstat><d:prop><d:displayname>Work Calendar</d:displayname><d:resourcetype><d:collection/><cs:calendar/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>",
            )
        }
        other => m.reject(format!("CalDAV PROPFIND: unexpected path {other}")),
    }
}

fn caldav_report(m: &mut Mock, c: &Call) -> Response {
    if !c.path.starts_with("/dav/calendars/ann/work") {
        return m.reject(format!("CalDAV REPORT: unexpected path {}", c.path));
    }
    if c.depth.as_deref() != Some("1") {
        return m.reject(format!("CalDAV REPORT: Depth {:?} is not 1", c.depth));
    }
    if c.content_type
        .as_deref()
        .is_none_or(|t| !t.starts_with("application/xml"))
    {
        return m.reject("CalDAV REPORT: content type is not application/xml".to_owned());
    }
    for needle in [
        "calendar-query",
        "calendar-data",
        "expand",
        "time-range",
        "VEVENT",
    ] {
        if !c.body.contains(needle) {
            return m.reject(format!("CalDAV REPORT: body lacks {needle}"));
        }
    }
    if m.caldav_error {
        return json_reply(500, json!({"error": "server broke"}));
    }
    if m.caldav_rate_once {
        m.caldav_rate_once = false;
        return reply_with(429, "text/plain", "Slow down", ("retry-after", "1"));
    }
    let data = xml_escape(&m.ics);
    reply(
        207,
        "application/xml; charset=utf-8",
        format!(
            "<d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/dav/calendars/ann/work/events.ics</d:href><d:propstat><d:prop><cs:calendar-data>{data}</cs:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"
        ),
    )
}

fn valid_ics_body(body: &str) -> Result<(), String> {
    let text = body.replace("\r\n", "\n");
    for line in text.split('\n') {
        if line.len() > 75 {
            return Err(format!(
                "line is {} octets (over 75): {}",
                line.len(),
                &line[..40.min(line.len())]
            ));
        }
        if line.to_ascii_uppercase().starts_with("METHOD:") {
            return Err("calendar object resource must not have METHOD (RFC 4791 4.1)".to_owned());
        }
    }
    for needle in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "BEGIN:VEVENT",
        "UID:",
        "DTSTAMP:",
        "DTSTART",
        "END:VEVENT",
        "END:VCALENDAR",
    ] {
        if !body.contains(needle) {
            return Err(format!("iCalendar body lacks {needle}"));
        }
    }
    Ok(())
}

fn caldav_put(m: &mut Mock, c: &Call) -> Response {
    if !c.path.starts_with("/dav/calendars/ann/work/") || !c.path.ends_with(".ics") {
        return m.reject(format!("CalDAV PUT: unexpected path {}", c.path));
    }
    if c.content_type
        .as_deref()
        .is_none_or(|t| !t.starts_with("text/calendar"))
    {
        return m.reject("CalDAV PUT: content type is not text/calendar".to_owned());
    }
    if let Err(why) = valid_ics_body(&c.body) {
        return m.reject(format!("CalDAV PUT: {why}"));
    }
    if m.redirect_put_once {
        m.redirect_put_once = false;
        return Response::builder()
            .status(StatusCode::TEMPORARY_REDIRECT)
            .header("location", "/dav/calendars/ann/work/moved.ics")
            .body(Body::empty())
            .expect("redirect");
    }
    reply(201, "text/plain", "")
}

fn feed(m: &mut Mock, c: &Call) -> Response {
    if c.accept
        .as_deref()
        .is_none_or(|a| !a.contains("text/calendar"))
    {
        return m.reject("ICS feed: Accept header does not allow text/calendar".to_owned());
    }
    reply(200, "text/calendar; charset=utf-8", m.ics.clone())
}

fn page_index(q: &BTreeMap<String, String>, key: &str, prefix: &str) -> Option<usize> {
    q.get(key)
        .and_then(|t| t.strip_prefix(prefix))
        .and_then(|n| n.parse().ok())
}

// ---------------------------------------------------------------- test helpers

pub async fn seed_project(app: &TestApp, owner: &Client) -> (i64, i64) {
    let uid = owner.user_id;
    app.write(move |tx| {
        let now = "2026-03-01T08:00:00Z";
        tx.execute(
            "INSERT INTO clients (name, created_at, updated_at) VALUES ('Harbour Client', ?1, ?1)",
            [now],
        )?;
        let client_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO projects (name, client_id, created_at, updated_at) VALUES ('Harbour', ?1, ?2, ?2)",
            params![client_id, now],
        )?;
        let project_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tasks (project_id, name, created_by, created_at, updated_at) VALUES (?1, 'Review', ?2, ?3, ?3)",
            params![project_id, uid, now],
        )?;
        let task_id = tx.last_insert_rowid();
        Ok((project_id, task_id))
    })
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn seed_entry(
    app: &TestApp,
    user_id: i64,
    project_id: Option<i64>,
    task_id: Option<i64>,
    start: &str,
    end: &str,
    seconds: i64,
    notes: &str,
) -> i64 {
    let start = start.to_owned();
    let end = end.to_owned();
    let notes = notes.to_owned();
    app.write(move |tx| {
        let work_date = &start[..10];
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, task_id, work_date, start_time, end_time,
                 duration_seconds, notes, source, billable, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'manual', 1, ?9, ?9)",
            params![
                user_id,
                project_id,
                task_id,
                work_date,
                start,
                end,
                seconds,
                notes,
                "2026-03-01T08:00:00Z"
            ],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

pub async fn seed_leave(app: &TestApp, user_id: i64, start: &str, end: &str) -> i64 {
    let start = start.to_owned();
    let end = end.to_owned();
    app.write(move |tx| {
        let now = "2026-03-01T08:00:00Z";
        tx.execute(
            "INSERT OR IGNORE INTO leave_types (name, code, is_paid, enabled, created_at, updated_at)
             VALUES ('Vacation', 'vacation', 1, 1, ?1, ?1)",
            [now],
        )?;
        let type_id: i64 =
            tx.query_row("SELECT id FROM leave_types WHERE code = 'vacation'", [], |x| {
                x.get(0)
            })?;
        tx.execute(
            "INSERT INTO time_off_requests (user_id, leave_type_id, start_date, end_date, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'approved', ?5, ?5)",
            params![user_id, type_id, start, end, now],
        )?;
        Ok(tx.last_insert_rowid())
    })
    .await
}

pub fn caldav_ics(meetings: &[(&str, &str, &str, &str)]) -> String {
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n");
    for (uid, summary, start, end) in meetings {
        text.push_str("BEGIN:VEVENT\r\n");
        text.push_str(&format!("UID:{uid}\r\n"));
        text.push_str(&format!("SUMMARY:{summary}\r\n"));
        text.push_str(&format!("DTSTART:{start}\r\n"));
        text.push_str(&format!("DTEND:{end}\r\n"));
        text.push_str("END:VEVENT\r\n");
    }
    text.push_str("END:VCALENDAR\r\n");
    text
}

pub const CALDAV_EVENTS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:m1\r\nSUMMARY:Client meeting\r\nDESCRIPTION:Kick-off\r\nLOCATION:Room 2\r\nDTSTART:20260303T090000Z\r\nDTEND:20260303T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:all-day\r\nSUMMARY:Company day\r\nDTSTART;VALUE=DATE:20260305\r\nDTEND;VALUE=DATE:20260306\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:own\r\nSUMMARY:[TT] Logged work\r\nDESCRIPTION:Time Will Bill: Created from time entry\r\nDTSTART:20260303T130000Z\r\nDTEND:20260303T140000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

pub async fn setup_caldav(client: &Client, extra: Value) -> i64 {
    let base = json!({
        "server_url": "https://dav.example.test/dav/",
        "calendar_url": "https://dav.example.test/dav/calendars/ann/work/",
        "calendar_name": "Work",
        "username": "ann",
        "password": "caldav-password",
        "auto_sync": false
    });
    let reply = client
        .post(&format!("{INTEGRATIONS}/caldav"), merge(base, extra))
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    reply.json["integration"]["id"].as_i64().expect("id")
}

pub async fn connect_google(
    app: &TestApp,
    user: &Client,
    mock: &Arc<Mutex<Mock>>,
) -> (i64, String) {
    set_setting(app, "google_calendar_client_id", "gcid").await;
    set_setting(app, "google_calendar_client_secret", "gcsecret").await;
    set_setting(app, "app_base_url", "https://office.example.test").await;
    let connect = user.get(&format!("{INTEGRATIONS}/google/connect")).await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let url = connect.json["authorization_url"]
        .as_str()
        .expect("url")
        .to_owned();
    let state = connect.json["state"].as_str().expect("state").to_owned();
    let done = user
        .get(&format!(
            "{INTEGRATIONS}/google/callback?state={state}&code=the-code"
        ))
        .await;
    assert_eq!(done.status, 302, "{}", done.text());
    let list = user.get(INTEGRATIONS).await;
    let id = list.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|i| i["provider"] == "google"))
        .and_then(|i| i["id"].as_i64())
        .expect("google integration id");
    let _ = mock;
    (id, url)
}

pub async fn connect_outlook(app: &TestApp, user: &Client, tenant: &str) -> (i64, String) {
    set_setting(app, "outlook_calendar_client_id", "ocid").await;
    set_setting(app, "outlook_calendar_client_secret", "ocsecret").await;
    set_setting(app, "outlook_calendar_tenant_id", tenant).await;
    set_setting(app, "app_base_url", "https://office.example.test").await;
    let connect = user.get(&format!("{INTEGRATIONS}/outlook/connect")).await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let url = connect.json["authorization_url"]
        .as_str()
        .expect("url")
        .to_owned();
    let state = connect.json["state"].as_str().expect("state").to_owned();
    let done = user
        .get(&format!(
            "{INTEGRATIONS}/outlook/callback?state={state}&code=ms-code"
        ))
        .await;
    assert_eq!(done.status, 302, "{}", done.text());
    let list = user.get(INTEGRATIONS).await;
    let id = list.json["items"]
        .as_array()
        .and_then(|items| items.iter().find(|i| i["provider"] == "outlook"))
        .and_then(|i| i["id"].as_i64())
        .expect("outlook integration id");
    (id, url)
}
