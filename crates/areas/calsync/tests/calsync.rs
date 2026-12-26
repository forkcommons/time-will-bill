use std::sync::{Arc, Mutex};

use twb_core::axum::Router;
use twb_core::axum::body::Body;
use twb_core::axum::extract::{Request, State};
use twb_core::axum::http::{Method, StatusCode};
use twb_core::axum::response::Response;
use twb_core::rusqlite::params;
use twb_core::serde_json::{Value, json};
use twb_core::testing::{Client, TestApp};

const INTEGRATIONS: &str = "/api/v1/calendar-integrations";
const PROPOSALS: &str = "/api/v1/calendar-proposals";

async fn app() -> TestApp {
    TestApp::new(vec![twb_calsync::area()]).await
}

async fn set_setting(app: &TestApp, key: &str, value: &str) {
    let key = key.to_owned();
    let value = value.to_owned();
    app.write(move |tx| tx.set_setting(&key, &value)).await;
}

fn merge(mut base: Value, extra: Value) -> Value {
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        base[key] = value;
    }
    base
}

// ---------------------------------------------------------------- stand-in server

#[derive(Debug, Clone)]
struct Call {
    method: String,
    path: String,
    query: String,
    auth: Option<String>,
    prefer: Option<String>,
    body: String,
}

#[derive(Default)]
struct Mock {
    calls: Vec<Call>,
    ics: String,
    google_events: Vec<Value>,
    outlook_events: Vec<Value>,
    messages: Vec<Value>,
    google_refreshes: i64,
    google_creates: i64,
    outlook_refreshes: i64,
    outlook_creates: i64,
    redirect_put_once: bool,
    caldav_error: bool,
}

impl Mock {
    fn count(&self, method: &str, path_has: &str) -> usize {
        self.calls
            .iter()
            .filter(|c| c.method == method && c.path.contains(path_has))
            .count()
    }

    fn find(&self, method: &str, path_has: &str) -> Option<&Call> {
        self.calls
            .iter()
            .find(|c| c.method == method && c.path.contains(path_has))
    }

    fn all(&self, method: &str, path_has: &str) -> Vec<&Call> {
        self.calls
            .iter()
            .filter(|c| c.method == method && c.path.contains(path_has))
            .collect()
    }
}

fn reply(status: u16, content_type: &str, body: impl Into<String>) -> Response {
    Response::builder()
        .status(StatusCode::from_u16(status).expect("status"))
        .header("content-type", content_type)
        .body(Body::from(body.into()))
        .expect("response")
}

fn json_reply(status: u16, value: Value) -> Response {
    reply(status, "application/json", value.to_string())
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

async fn stand_in(app: &TestApp, mock: Arc<Mutex<Mock>>) {
    let router = Router::new().fallback(stand_in_handler).with_state(mock);
    let _ = app.stand_in(router).await;
}

async fn stand_in_handler(State(state): State<Arc<Mutex<Mock>>>, request: Request) -> Response {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or("").to_owned();
    let auth = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let prefer = request
        .headers()
        .get("prefer")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let (_parts, body) = request.into_parts();
    let bytes = twb_core::axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let body_text = String::from_utf8_lossy(&bytes).into_owned();
    let mut m = state.lock().expect("mock");
    m.calls.push(Call {
        method: method.clone(),
        path: path.clone(),
        query: query.clone(),
        auth,
        prefer,
        body: body_text.clone(),
    });

    // ---- token endpoints (Google and Microsoft)
    if method == "POST" && (path == "/token" || path.ends_with("/oauth2/v2.0/token")) {
        let refresh = body_text.contains("grant_type=refresh_token");
        if path == "/token" {
            if refresh {
                m.google_refreshes += 1;
                let access = format!("ga-refreshed-{}", m.google_refreshes);
                return json_reply(200, json!({"access_token": access, "expires_in": 3600}));
            }
            return json_reply(
                200,
                json!({"access_token": "ga1", "refresh_token": "gr1", "expires_in": 3600}),
            );
        }
        if refresh {
            m.outlook_refreshes += 1;
            let access = format!("oa-refreshed-{}", m.outlook_refreshes);
            return json_reply(
                200,
                json!({"access_token": access, "refresh_token": "or-refreshed", "expires_in": 3600}),
            );
        }
        return json_reply(
            200,
            json!({"access_token": "oa1", "refresh_token": "or1", "expires_in": 3600}),
        );
    }

    // ---- Google
    if method == "GET" && path == "/v1/userinfo" {
        return json_reply(200, json!({"email": "synced@example.test"}));
    }
    if method == "GET" && path == "/calendar/v3/users/me/calendarList" {
        return json_reply(
            200,
            json!({"items": [{"id": "primary", "summary": "Primary", "primary": true}]}),
        );
    }
    if path.starts_with("/calendar/v3/calendars/") && path.ends_with("/events") {
        if method == "GET" {
            return json_reply(200, json!({"items": m.google_events}));
        }
        if method == "POST" {
            m.google_creates += 1;
            return json_reply(201, json!({"id": format!("ge-{}", m.google_creates)}));
        }
    }
    if path.starts_with("/calendar/v3/calendars/") && path.contains("/events/") {
        if method == "PUT" {
            return json_reply(200, json!({"id": "updated"}));
        }
        if method == "DELETE" {
            return reply(204, "text/plain", "");
        }
    }
    if method == "POST" && path == "/revoke" {
        return json_reply(200, json!({}));
    }

    // ---- Microsoft Graph
    if method == "GET" && path == "/v1.0/me" {
        return json_reply(
            200,
            json!({"mail": "outlook@example.test", "userPrincipalName": "outlook@example.test"}),
        );
    }
    if method == "GET" && path == "/v1.0/me/calendars" {
        return json_reply(
            200,
            json!({"value": [{"id": "cal1", "name": "Primary", "isDefaultCalendar": true}]}),
        );
    }
    if method == "GET" && path == "/v1.0/me/calendarView" {
        return json_reply(200, json!({"value": m.outlook_events}));
    }
    if method == "GET" && path == "/v1.0/me/messages" {
        return json_reply(200, json!({"value": m.messages}));
    }
    if method == "POST" && path == "/v1.0/me/calendars/calendar/events" {
        m.outlook_creates += 1;
        return json_reply(201, json!({"id": format!("oe-{}", m.outlook_creates)}));
    }
    if path.starts_with("/v1.0/me/calendars/calendar/events/") {
        if method == "PATCH" {
            return json_reply(200, json!({}));
        }
        if method == "DELETE" {
            return reply(204, "text/plain", "");
        }
    }

    // ---- CalDAV
    if method == "PROPFIND" {
        let body = match path.as_str() {
            "/dav/" | "/dav" => "<d:multistatus xmlns:d=\"DAV:\"><d:response><d:propstat><d:prop><d:current-user-principal><d:href>/dav/principals/ann/</d:href></d:current-user-principal></d:prop></d:propstat></d:response></d:multistatus>".to_owned(),
            "/dav/principals/ann/" => "<d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:propstat><d:prop><cs:calendar-home-set><d:href>/dav/calendars/ann/</d:href></cs:calendar-home-set></d:prop></d:propstat></d:response></d:multistatus>".to_owned(),
            "/dav/calendars/ann/" => "<d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/dav/calendars/ann/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response><d:response><d:href>/dav/calendars/ann/work/</d:href><d:propstat><d:prop><d:displayname>Work Calendar</d:displayname><d:resourcetype><d:collection/><cs:calendar/></d:resourcetype></d:prop></d:propstat></d:response></d:multistatus>".to_owned(),
            _ => return json_reply(404, json!({"error": "no such path"})),
        };
        return reply(207, "application/xml; charset=utf-8", body);
    }
    if method == "REPORT" && path.starts_with("/dav/calendars/ann/work") {
        if m.caldav_error {
            return json_reply(500, json!({"error": "server broke"}));
        }
        let data = xml_escape(&m.ics);
        return reply(
            207,
            "application/xml; charset=utf-8",
            format!(
                "<d:multistatus xmlns:d=\"DAV:\" xmlns:cs=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/dav/calendars/ann/work/events.ics</d:href><d:propstat><d:prop><cs:calendar-data>{data}</cs:calendar-data></d:prop></d:propstat></d:response></d:multistatus>"
            ),
        );
    }
    if method == "PUT" && path.starts_with("/dav/calendars/ann/work/") {
        if m.redirect_put_once {
            m.redirect_put_once = false;
            return Response::builder()
                .status(StatusCode::TEMPORARY_REDIRECT)
                .header("location", "/dav/calendars/ann/work/moved.ics")
                .body(Body::empty())
                .expect("redirect");
        }
        return reply(201, "text/plain", "");
    }
    if method == "DELETE" && path.starts_with("/dav/") {
        return reply(204, "text/plain", "");
    }

    // ---- ICS feed
    if method == "GET" && path == "/feed.ics" {
        return reply(200, "text/calendar", m.ics.clone());
    }

    json_reply(
        404,
        json!({"error": format!("no route for {method} {path}")}),
    )
}

// ---------------------------------------------------------------- test data

async fn seed_project(app: &TestApp, owner: &Client) -> (i64, i64) {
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
async fn seed_entry(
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

async fn seed_leave(app: &TestApp, user_id: i64, start: &str, end: &str) -> i64 {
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

fn caldav_ics(meetings: &[(&str, &str, &str, &str)]) -> String {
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

const CALDAV_EVENTS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:m1\r\nSUMMARY:Client meeting\r\nDESCRIPTION:Kick-off\r\nLOCATION:Room 2\r\nDTSTART:20260303T090000Z\r\nDTEND:20260303T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:all-day\r\nSUMMARY:Company day\r\nDTSTART;VALUE=DATE:20260305\r\nDTEND;VALUE=DATE:20260306\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:own\r\nSUMMARY:[TT] Logged work\r\nDESCRIPTION:Time Will Bill: Created from time entry\r\nDTSTART:20260303T130000Z\r\nDTEND:20260303T140000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

async fn setup_caldav(client: &Client, extra: Value) -> i64 {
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

// ---------------------------------------------------------------- tests

#[tokio::test]
async fn caldav_setup_validates_input_and_saves_secrets_sealed() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.manager().await;

    // Nothing to connect: both addresses missing.
    let bad = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({"username": "ann"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(!bad.json["fields"]["server_url"].is_null());

    // A wrong scheme and an out-of-range lookback.
    let bad = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({"server_url": "ftp://dav.example.test/", "username": "ann", "password": "pw"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    let bad = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({
                "server_url": "https://dav.example.test/dav/",
                "username": "ann",
                "password": "pw",
                "lookback_days": 400
            }),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(!bad.json["fields"]["lookback_days"].is_null());

    // A project that is not there.
    let bad = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({
                "server_url": "https://dav.example.test/dav/",
                "username": "ann",
                "password": "pw",
                "default_project_id": 999
            }),
        )
        .await;
    assert_eq!(bad.status, 400);

    // Password is needed on the first setup.
    let bad = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({"server_url": "https://dav.example.test/dav/", "username": "ann"}),
        )
        .await;
    assert_eq!(bad.status, 400);
    assert!(!bad.json["fields"]["password"].is_null());

    let id = setup_caldav(
        &ann,
        json!({
            "verify_ssl": false,
            "lookback_days": 30,
            "sync_direction": "bidirectional",
            "sync_interval": 15,
            "auto_sync": true
        }),
    )
    .await;

    let list = ann.get(INTEGRATIONS).await;
    assert_eq!(list.status, 200, "{}", list.json);
    assert_eq!(list.json["total"], 1);
    let integration = &list.json["items"][0];
    assert_eq!(integration["provider"], "caldav");
    assert_eq!(integration["has_credentials"], true);
    assert_eq!(integration["calendar_name"], "Work");
    assert_eq!(integration["sync_settings"]["lookback_days"], 30);
    assert_eq!(integration["sync_settings"]["lookback_days"], 30);
    assert_eq!(
        integration["sync_settings"]["sync_direction"],
        "bidirectional"
    );
    assert_eq!(integration["sync_settings"]["verify_ssl"], false);
    assert_eq!(integration["sync_settings"]["sync_interval"], 15);
    assert_eq!(integration["sync_settings"]["username"], "ann");

    // The password is sealed in the database, never sent back.
    let (sealed, settings_json): (String, String) = app
        .read(move |r| {
            Ok((
                r.query_row(
                    "SELECT access_token FROM calendar_integrations WHERE id = ?1",
                    [id],
                    |x| x.get(0),
                )?,
                r.query_row(
                    "SELECT sync_settings FROM calendar_integrations WHERE id = ?1",
                    [id],
                    |x| x.get(0),
                )?,
            ))
        })
        .await;
    assert!(sealed.starts_with("sealed:v1:"), "{sealed}");
    assert!(!sealed.contains("caldav-password"));
    assert!(!settings_json.contains("caldav-password"));
    let sealed_for_open = sealed.clone();
    let opened: String = app
        .read(move |r| twb_calsync::store::open_secret(r, &sealed_for_open))
        .await;
    assert_eq!(opened, "caldav-password");

    // Keeping the password when it is left empty.
    let updated = ann
        .put(
            &format!("{INTEGRATIONS}/{id}"),
            json!({"calendar_name": "Office", "sync_direction": "calendar_to_time_tracker"}),
        )
        .await;
    assert_eq!(updated.status, 200, "{}", updated.json);
    assert_eq!(updated.json["integration"]["calendar_name"], "Office");
    assert_eq!(updated.json["integration"]["has_credentials"], true);
    assert_eq!(
        updated.json["integration"]["sync_settings"]["sync_direction"],
        "calendar_to_time_tracker"
    );
    let still: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token FROM calendar_integrations WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(still, sealed);

    // Another person sees nothing of it.
    assert_eq!(bob.get(&format!("{INTEGRATIONS}/{id}")).await.status, 404);
    assert_eq!(
        bob.put(
            &format!("{INTEGRATIONS}/{id}"),
            json!({"calendar_name": "Mine"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        bob.post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.delete(&format!("{INTEGRATIONS}/{id}")).await.status,
        404
    );
    assert_eq!(bob.get(INTEGRATIONS).await.json["total"], 0);
    assert_eq!(app.anonymous().get(INTEGRATIONS).await.status, 401);

    // Wrong filters are refused.
    assert_eq!(
        ann.get(&format!("{INTEGRATIONS}?provider=paper"))
            .await
            .status,
        400
    );
    assert_eq!(
        ann.get(&format!("{PROPOSALS}?status=maybe")).await.status,
        400
    );

    // Disconnect removes the connection and its history.
    let gone = ann.delete(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    assert_eq!(ann.get(INTEGRATIONS).await.json["total"], 0);
}

#[tokio::test]
async fn caldav_sync_proposes_meetings_and_accept_creates_one_time_entry_never_twice() {
    let app = app().await;
    let ann = app.member().await;
    let bob = app.manager().await;
    let mock = Arc::new(Mutex::new(Mock {
        ics: CALDAV_EVENTS.to_owned(),
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;

    let id = setup_caldav(&ann, json!({"sync_direction": "calendar_to_time_tracker"})).await;

    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true);
    assert_eq!(first.json["proposed"], 1);
    assert_eq!(first.json["skipped"], 2);
    assert_eq!(first.json["exported"], 0);
    assert!(first.json["sync_event_id"].as_i64().is_some());
    assert_eq!(first.json["sync_event"]["event_type"], "sync");
    assert_eq!(first.json["sync_event"]["direction"], "from_calendar");
    assert_eq!(first.json["sync_event"]["status"], "synced");

    // The CalDAV request carries basic auth and the time range.
    let report = mock
        .lock()
        .unwrap()
        .find("REPORT", "/dav/")
        .cloned()
        .unwrap();
    assert!(
        report
            .auth
            .as_deref()
            .is_some_and(|a| a.starts_with("Basic "))
    );

    // A second sync never proposes the same meetings again.
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0);
    assert_eq!(second.json["skipped"], 3);
    let list = ann.get(PROPOSALS).await;
    assert_eq!(list.json["total"], 1);
    let items = list.json["items"].as_array().unwrap();
    let first_item = items.iter().find(|p| p["external_id"] == "m1").unwrap();
    assert_eq!(first_item["title"], "Client meeting");
    assert_eq!(first_item["provider"], "caldav");
    assert_eq!(first_item["status"], "proposed");
    assert_eq!(first_item["duration_seconds"], 3600);
    assert_eq!(first_item["start_time"], "2026-03-03T09:00:00Z");
    assert_eq!(first_item["end_time"], "2026-03-03T10:00:00Z");
    assert_eq!(first_item["calendar_name"], "Work");
    assert_eq!(first_item["location"], "Room 2");

    // Accepting one makes exactly one time entry.
    let pid = first_item["id"].as_i64().unwrap();
    let accepted = ann
        .post(&format!("{PROPOSALS}/{pid}/accept"), json!({}))
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.json);
    let entry_id = accepted.json["time_entry_id"].as_i64().unwrap();
    assert_eq!(accepted.json["proposal"]["status"], "accepted");
    assert_eq!(
        accepted.json["proposal"]["time_entry_id"].as_i64(),
        Some(entry_id)
    );

    let entry: (i64, Option<i64>, String, String, String, i64, String, String, bool) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT user_id, project_id, work_date, start_time, end_time, duration_seconds, notes, source, billable
                 FROM time_entries WHERE id = ?1",
                [entry_id],
                |x| {
                    Ok((
                        x.get(0)?,
                        x.get(1)?,
                        x.get(2)?,
                        x.get(3)?,
                        x.get(4)?,
                        x.get(5)?,
                        x.get(6)?,
                        x.get(7)?,
                        x.get(8)?,
                    ))
                },
            )?)
        })
        .await;
    assert_eq!(entry.0, ann.user_id);
    assert_eq!(entry.1, None);
    assert_eq!(entry.2, "2026-03-03");
    assert_eq!(entry.3, "2026-03-03T09:00:00Z");
    assert_eq!(entry.4, "2026-03-03T10:00:00Z");
    assert_eq!(entry.5, 3600);
    assert_eq!(entry.6, "Client meeting [caldav:m1]");
    assert_eq!(entry.7, "auto");
    assert!(!entry.8);

    // Accepting it again is refused and makes no second entry.
    let again = ann
        .post(&format!("{PROPOSALS}/{pid}/accept"), json!({}))
        .await;
    assert_eq!(again.status, 409, "{}", again.json);
    assert_eq!(again.json["code"], "already_accepted");
    let count: i64 = app
        .read(move |r| Ok(r.query_row("SELECT count(*) FROM time_entries", [], |x| x.get(0))?))
        .await;
    assert_eq!(count, 1);

    // A new meeting appears; dismiss one and accept all the rest.
    mock.lock().unwrap().ics = caldav_ics(&[
        ("m5", "Dismiss me", "20260303T150000Z", "20260303T160000Z"),
        ("m6", "Accept me", "20260303T160000Z", "20260303T170000Z"),
    ]);
    let third = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(third.json["proposed"], 2, "{}", third.json);
    let list = ann.get(&format!("{PROPOSALS}?status=proposed")).await;
    assert_eq!(list.json["total"], 2);
    let m5 = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["external_id"] == "m5")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let _m6 = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["external_id"] == "m6")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let dismissed = ann
        .post(&format!("{PROPOSALS}/{m5}/dismiss"), json!({}))
        .await;
    assert_eq!(dismissed.status, 200, "{}", dismissed.json);
    assert_eq!(dismissed.json["proposal"]["status"], "dismissed");
    assert_eq!(
        ann.post(&format!("{PROPOSALS}/{m5}/accept"), json!({}))
            .await
            .json["code"],
        "dismissed"
    );
    let all = ann
        .post(&format!("{PROPOSALS}/accept-all"), json!({}))
        .await;
    assert_eq!(all.status, 200, "{}", all.json);
    assert_eq!(all.json["accepted"], 1);
    assert_eq!(all.json["time_entry_ids"].as_array().unwrap().len(), 1);
    let second_entry = all.json["time_entry_ids"][0].as_i64().unwrap();

    // A dismissed meeting never comes back as proposed.
    let fourth = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(fourth.json["proposed"], 0);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 3);

    // Another person neither sees nor accepts these rows.
    assert_eq!(bob.get(PROPOSALS).await.json["total"], 0);
    assert_eq!(
        bob.post(&format!("{PROPOSALS}/{pid}/accept"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.post(&format!("{PROPOSALS}/{pid}/dismiss"), json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        bob.post(&format!("{PROPOSALS}/accept-all"), json!({}))
            .await
            .json["accepted"],
        0
    );

    let entries: Vec<String> = app
        .read(move |r| {
            let mut q = r.prepare("SELECT notes FROM time_entries ORDER BY id")?;
            let rows = q.query_map([], |x| x.get(0))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().any(|n| n.contains("[caldav:m1]")));
    assert!(
        entries.iter().any(|n| *n == "Accept me [caldav:m6]"),
        "{entries:?}"
    );
    assert_ne!(second_entry, entry_id);

    // A project passed on accept is used, but only one of this person's projects.
    let (project_id, _) = seed_project(&app, &ann).await;
    let other_project: i64 = app
        .write(move |tx| {
            let now = "2026-03-01T08:00:00Z";
            tx.execute(
                "INSERT INTO clients (name, created_at, updated_at) VALUES ('Other Client', ?1, ?1)",
                [now],
            )?;
            let cid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO projects (name, client_id, created_at, updated_at) VALUES ('Other', ?1, ?2, ?2)",
                params![cid, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;
    mock.lock().unwrap().ics =
        caldav_ics(&[("m7", "With project", "20260303T170000Z", "20260303T180000Z")]);
    ann.post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    let p7: i64 = ann.get(&format!("{PROPOSALS}?status=proposed")).await.json["items"][0]["id"]
        .as_i64()
        .unwrap();
    let bad = ann
        .post(
            &format!("{PROPOSALS}/{p7}/accept"),
            json!({"project_id": 999}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    let good = ann
        .post(
            &format!("{PROPOSALS}/{p7}/accept"),
            json!({"project_id": project_id}),
        )
        .await;
    assert_eq!(good.status, 200, "{}", good.json);
    let stored_project: Option<i64> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT project_id FROM time_entries WHERE id = ?1",
                [good.json["time_entry_id"].as_i64().unwrap()],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(stored_project, Some(project_id));
    assert_ne!(project_id, other_project);

    // The integration status is saved and shown.
    let detail = ann.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(detail.status, 200, "{}", detail.json);
    assert_eq!(detail.json["integration"]["last_sync_status"], "success");
    assert!(detail.json["integration"]["last_sync_at"].is_string());
    assert!(detail.json["sync_events"].as_array().unwrap().len() >= 3);
}

#[tokio::test]
async fn caldav_test_connection_and_export_with_redirect_and_leave_removal() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock {
        redirect_put_once: true,
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;

    // Discovery-only setup (server URL, no calendar URL).
    let reply = ann
        .post(
            &format!("{INTEGRATIONS}/caldav"),
            json!({
                "server_url": "https://dav.example.test/dav/",
                "username": "ann",
                "password": "caldav-password",
                "auto_sync": false
            }),
        )
        .await;
    assert_eq!(reply.status, 200, "{}", reply.json);
    let discover_id = reply.json["integration"]["id"].as_i64().unwrap();
    let test = ann
        .post(&format!("{INTEGRATIONS}/{discover_id}/test"), json!({}))
        .await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(
        test.json["message"],
        "Connected to CalDAV. Found 1 calendars."
    );
    assert_eq!(test.json["calendars"][0]["name"], "Work Calendar");
    let propfind = mock.lock().unwrap().count("PROPFIND", "/dav/");
    assert_eq!(propfind, 3);

    // A calendar-URL connection that exports time entries and approved leave.
    let id = setup_caldav(&ann, json!({"sync_direction": "time_tracker_to_calendar"})).await;
    let (project_id, task_id) = seed_project(&app, &ann).await;
    seed_entry(
        &app,
        ann.user_id,
        Some(project_id),
        Some(task_id),
        "2026-03-03T08:00:00Z",
        "2026-03-03T09:00:00Z",
        3600,
        "Worked on the annex",
    )
    .await;
    let leave_id = seed_leave(&app, ann.user_id, "2026-03-09", "2026-03-11").await;
    let uid = ann.user_id;
    let event_id: i64 = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO calendar_events (user_id, title, description, start_time, end_time, all_day, event_type, created_at, updated_at)
                 VALUES (?1, 'Client workshop', 'Agenda', '2026-03-04T14:00:00Z', '2026-03-04T15:00:00Z', 0, 'event', '2026-03-01T08:00:00Z', '2026-03-01T08:00:00Z')",
                [uid],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await;

    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(first.json["exported"], 3, "{}", first.json);
    assert_eq!(first.json["proposed"], 0);

    // The first PUT was redirected (307) and followed with the same method and body.
    {
        let m = mock.lock().unwrap();
        let puts = m.all("PUT", "/dav/calendars/ann/work/");
        assert_eq!(puts.len(), 4, "{puts:?}");
        assert!(puts.iter().any(|c| c.path.ends_with("moved.ics")));
        let event_put = puts
            .iter()
            .find(|c| {
                c.body.contains(&format!(
                    "UID:timetracker-calendarevent-{event_id}@timetracker.local"
                ))
            })
            .expect("calendar event ical");
        assert!(event_put.body.contains("SUMMARY:Client workshop"));
        assert!(event_put.body.contains(&format!(
            "Time Will Bill: Created from calendar event [CalendarEvent: {event_id}]"
        )));
        assert!(event_put.body.contains("Agenda"));
        let entry_put = puts
            .iter()
            .find(|c| c.body.contains("UID:timetracker-1@timetracker.local"))
            .expect("time entry ical");
        assert!(entry_put.body.contains("SUMMARY:Harbour - Review"));
        assert!(
            entry_put
                .body
                .contains("DESCRIPTION:Time Will Bill: Created from time entry")
        );
        assert!(entry_put.body.contains("Worked on the annex"));
        assert!(entry_put.body.contains("DTSTART:20260303T080000Z"));
        assert!(entry_put.body.contains("DTEND:20260303T090000Z"));
        let leave_put = puts
            .iter()
            .find(|c| c.body.contains("UID:timetracker-leave-1@timetracker.local"))
            .expect("leave ical");
        assert!(leave_put.body.contains("SUMMARY:Time off: Vacation"));
        assert!(leave_put.body.contains("DTSTART;VALUE=DATE:20260309"));
        assert!(leave_put.body.contains("DTEND;VALUE=DATE:20260312"));
    }

    let links: Vec<(String, i64, String)> = app
        .read(move |r| {
            let mut q = r.prepare(
                "SELECT kind, local_id, external_id FROM calendar_event_links ORDER BY kind, local_id",
            )?;
            let rows = q.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        })
        .await;
    assert_eq!(links.len(), 3, "{links:?}");
    assert!(links.iter().any(|(kind, local, ext)| kind == "leave"
        && *local == leave_id
        && ext == "timetracker-leave-1@timetracker.local"));
    assert!(links.iter().any(|(kind, local, ext)| kind == "time_entry"
        && *local == 1
        && ext == "timetracker-1@timetracker.local"));
    assert!(
        links
            .iter()
            .any(|(kind, local, _)| kind == "calendar_event" && *local == event_id)
    );

    // A rejected leave is removed from the calendar on the next sync.
    app.write(move |tx| {
        tx.execute(
            "UPDATE time_off_requests SET status = 'rejected' WHERE id = ?1",
            [leave_id],
        )?;
        Ok(())
    })
    .await;
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.status, 200, "{}", second.json);
    assert_eq!(second.json["exported"], 2, "{}", second.json);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.count("DELETE", "timetracker-leave-1"), 1);
        let left: Vec<_> = m
            .all("PUT", "/dav/calendars/ann/work/")
            .into_iter()
            .filter(|c| c.body.contains("timetracker-leave-1"))
            .collect();
        // The first sync wrote the leave (PUT), the second did not.
        assert_eq!(left.len(), 1);
    }
    let leave_links: i64 = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT count(*) FROM calendar_event_links WHERE kind = 'leave'",
                [],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(leave_links, 0);

    // Test connection with a calendar URL only runs a REPORT.
    let direct = setup_caldav(
        &ann,
        json!({"sync_direction": "calendar_to_time_tracker", "server_url": null}),
    )
    .await;
    let test = ann
        .post(&format!("{INTEGRATIONS}/{direct}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(test.json["message"], "Connected to CalDAV calendar.");

    // A failing sync is recorded as an error, not pretended to be a success.
    mock.lock().unwrap().caldav_error = true;
    let failed = ann
        .post(&format!("{INTEGRATIONS}/{direct}/sync"), json!({}))
        .await;
    assert_eq!(failed.status, 200, "{}", failed.json);
    assert_eq!(failed.json["success"], false, "{}", failed.json);
    assert!(
        failed.json["message"]
            .as_str()
            .unwrap()
            .contains("HTTP 500")
    );
    assert_eq!(failed.json["sync_event"]["status"], "failed");
    let detail = ann.get(&format!("{INTEGRATIONS}/{direct}")).await;
    assert_eq!(detail.json["integration"]["last_sync_status"], "error");
    assert!(
        detail.json["integration"]["last_sync_error"]
            .as_str()
            .is_some()
    );
}

#[tokio::test]
async fn google_oauth_connect_callback_sync_refresh_and_disconnect() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;

    // Without the office OAuth app the connect door says what is missing.
    let missing = ann.get(&format!("{INTEGRATIONS}/google/connect")).await;
    assert_eq!(missing.status, 400, "{}", missing.json);

    set_setting(&app, "google_calendar_client_id", "gcid").await;
    set_setting(&app, "google_calendar_client_secret", "gcsecret").await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;

    let connect = ann.get(&format!("{INTEGRATIONS}/google/connect")).await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let url = connect.json["authorization_url"].as_str().unwrap();
    assert!(
        url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"),
        "{url}"
    );
    assert!(url.contains("client_id=gcid"), "{url}");
    assert!(
        url.contains("redirect_uri=https%3A%2F%2Foffice.example.test%2Fapi%2Fv1%2Fcalendar-integrations%2Fgoogle%2Fcallback"),
        "{url}"
    );
    assert!(url.contains("prompt=consent"), "{url}");
    let state = connect.json["state"].as_str().unwrap().to_owned();

    // A wrong state is refused.
    let bad = ann
        .get(&format!(
            "{INTEGRATIONS}/google/callback?state=wrong&code=abc"
        ))
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);

    // The real callback stores sealed tokens and points the browser back to the screen.
    let done = ann
        .get(&format!(
            "{INTEGRATIONS}/google/callback?state={state}&code=the-code"
        ))
        .await;
    assert_eq!(done.status, 302, "{}", done.text());
    assert_eq!(
        done.headers.get("location").and_then(|v| v.to_str().ok()),
        Some("/calendar/integrations?connected=google")
    );
    let list = ann.get(INTEGRATIONS).await;
    let integration = &list.json["items"][0];
    assert_eq!(integration["provider"], "google");
    assert_eq!(integration["is_active"], true);
    assert_eq!(integration["sync_settings"]["email"], "synced@example.test");
    assert_eq!(integration["sync_settings"]["calendar_id"], "primary");
    assert_eq!(
        integration["sync_settings"]["sync_direction"],
        "bidirectional"
    );
    let id = integration["id"].as_i64().unwrap();

    // The code exchange used the configured app and sent the same redirect address.
    {
        let m = mock.lock().unwrap();
        let token = m.find("POST", "/token").expect("token call");
        assert!(token.body.contains("code=the-code"));
        assert!(token.body.contains("client_id=gcid"));
        assert!(token.body.contains("grant_type=authorization_code"));
        let info = m.find("GET", "/v1/userinfo").expect("userinfo call");
        assert_eq!(info.auth.as_deref(), Some("Bearer ga1"));
    }
    let (sealed_access, sealed_refresh): (String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token, refresh_token FROM calendar_integrations WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert!(sealed_access.starts_with("sealed:v1:"), "{sealed_access}");
    assert!(sealed_refresh.starts_with("sealed:v1:"));
    assert!(!sealed_access.contains("ga1"));

    // Test connection lists the calendars.
    mock.lock().unwrap().google_events = vec![
        json!({
            "id": "g1",
            "summary": "Board meeting",
            "description": "Quarterly review",
            "location": "HQ",
            "start": {"dateTime": "2026-03-03T11:00:00Z"},
            "end": {"dateTime": "2026-03-03T12:00:00Z"}
        }),
        json!({
            "id": "g2",
            "summary": "[TT] My entry",
            "description": "Time Will Bill: Created from time entry",
            "start": {"dateTime": "2026-03-03T13:00:00Z"},
            "end": {"dateTime": "2026-03-03T14:00:00Z"}
        }),
        json!({
            "id": "g3",
            "summary": "All day",
            "start": {"date": "2026-03-05"},
            "end": {"date": "2026-03-06"}
        }),
    ];
    let test = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.status, 200, "{}", test.json);
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(test.json["message"], "Connected (1 calendars)");
    assert_eq!(test.json["calendars"][0]["id"], "primary");

    // Time entries and approved leave go out; a meeting becomes a proposed hour.
    let (project_id, task_id) = seed_project(&app, &ann).await;
    seed_entry(
        &app,
        ann.user_id,
        Some(project_id),
        Some(task_id),
        "2026-03-03T08:00:00Z",
        "2026-03-03T09:00:00Z",
        3600,
        "Notes for the calendar",
    )
    .await;
    seed_leave(&app, ann.user_id, "2026-03-09", "2026-03-11").await;

    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(first.json["proposed"], 1, "{}", first.json);
    assert_eq!(first.json["skipped"], 2, "{}", first.json);
    assert_eq!(first.json["exported"], 2, "{}", first.json);
    {
        let m = mock.lock().unwrap();
        let fetch = m
            .find("GET", "/calendar/v3/calendars/primary/events")
            .unwrap();
        assert_eq!(fetch.auth.as_deref(), Some("Bearer ga1"));
        assert!(fetch.query.contains("singleEvents=true"));
        let posts = m.all("POST", "/calendar/v3/calendars/primary/events");
        assert_eq!(
            posts.len(),
            2,
            "{:?}",
            posts.iter().map(|c| &c.body).collect::<Vec<_>>()
        );
        let entry_body: Value = posts
            .iter()
            .map(|c| serde_json::from_str(&c.body).unwrap())
            .find(|b: &Value| b["summary"] == "Harbour - Review")
            .expect("time entry body");
        assert!(
            entry_body["description"]
                .as_str()
                .unwrap()
                .starts_with("Time Will Bill: Created from time entry")
        );
        assert!(
            entry_body["description"]
                .as_str()
                .unwrap()
                .contains("Notes for the calendar")
        );
        assert_eq!(entry_body["colorId"], "9");
        assert_eq!(entry_body["start"]["dateTime"], "2026-03-03T08:00:00Z");
        let leave_body: Value = posts
            .iter()
            .map(|c| serde_json::from_str(&c.body).unwrap())
            .find(|b: &Value| b["summary"] == "Time off: Vacation")
            .expect("leave body");
        assert_eq!(leave_body["start"]["date"], "2026-03-09");
        assert_eq!(leave_body["end"]["date"], "2026-03-12");
    }

    let proposals = ann.get(PROPOSALS).await;
    assert_eq!(proposals.json["total"], 1);
    let proposal = &proposals.json["items"][0];
    assert_eq!(proposal["external_id"], "g1");
    assert_eq!(proposal["provider"], "google");
    assert_eq!(proposal["description"], "Quarterly review");
    let pid = proposal["id"].as_i64().unwrap();
    let accepted = ann
        .post(&format!("{PROPOSALS}/{pid}/accept"), json!({}))
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.json);
    let notes: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT notes FROM time_entries WHERE id = ?1",
                [accepted.json["time_entry_id"].as_i64().unwrap()],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(notes, "Board meeting [gcal:g1]");

    // A second sync updates the exported events instead of making new ones.
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["exported"], 2, "{}", second.json);
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.count("POST", "/calendar/v3/calendars/primary/events"), 2);
        assert_eq!(m.count("PUT", "/v3/calendars/primary/events/"), 2);
    }

    // An expired access token is renewed with the refresh token and saved sealed.
    app.write(move |tx| {
        tx.execute(
            "UPDATE calendar_integrations SET token_expires_at = '2026-03-01T00:00:00Z' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    mock.lock().unwrap().google_events = vec![];
    let third = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(third.status, 200, "{}", third.json);
    assert_eq!(third.json["success"], true, "{}", third.json);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.google_refreshes, 1);
        let refresh_call = m
            .all("POST", "/token")
            .into_iter()
            .find(|c| c.body.contains("grant_type=refresh_token"))
            .expect("refresh call");
        assert!(refresh_call.body.contains("refresh_token=gr1"));
        let fetches = m.all("GET", "/calendar/v3/calendars/primary/events");
        let fetch = fetches.last().expect("events call");
        assert_eq!(fetch.auth.as_deref(), Some("Bearer ga-refreshed-1"));
    }
    let renewed: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token FROM calendar_integrations WHERE id = ?1",
                [id],
                |x| x.get(0),
            )?)
        })
        .await;
    assert!(renewed.starts_with("sealed:v1:"));
    assert!(!renewed.contains("ga-refreshed-1"));

    // The old direction names are accepted, and the settings change.
    let changed = ann
        .put(
            &format!("{INTEGRATIONS}/{id}"),
            json!({"sync_direction": "import", "lookback_days": "45", "calendar_name": "Team"}),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.json);
    assert_eq!(
        changed.json["integration"]["sync_settings"]["sync_direction"],
        "calendar_to_time_tracker"
    );
    assert_eq!(
        changed.json["integration"]["sync_settings"]["lookback_days"],
        45
    );
    assert_eq!(changed.json["integration"]["calendar_name"], "Team");

    // Disconnect tells Google to revoke the connection, then removes the row.
    let gone = ann
        .post(&format!("{INTEGRATIONS}/{id}/disconnect"), json!({}))
        .await;
    assert_eq!(gone.status, 200, "{}", gone.json);
    assert_eq!(gone.json["ok"], true);
    {
        let m = mock.lock().unwrap();
        let revoke = m.find("POST", "/revoke").expect("revoke call");
        assert!(revoke.query.contains("token="), "{}", revoke.query);
    }
    assert_eq!(ann.get(INTEGRATIONS).await.json["total"], 0);
}

#[tokio::test]
async fn outlook_oauth_graph_sync_leave_export_and_refresh() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock::default()));
    stand_in(&app, mock.clone()).await;

    set_setting(&app, "outlook_calendar_client_id", "ocid").await;
    set_setting(&app, "outlook_calendar_client_secret", "ocsecret").await;
    set_setting(&app, "outlook_calendar_tenant_id", "mytenant").await;
    set_setting(&app, "app_base_url", "https://office.example.test").await;

    let connect = ann.get(&format!("{INTEGRATIONS}/outlook/connect")).await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    let url = connect.json["authorization_url"].as_str().unwrap();
    assert!(
        url.starts_with("https://login.microsoftonline.com/mytenant/oauth2/v2.0/authorize?"),
        "{url}"
    );
    assert!(url.contains("client_id=ocid"));
    assert!(
        url.contains("scope=Calendars.ReadWrite%20offline_access%20User.Read"),
        "{url}"
    );
    assert!(url.contains("prompt=consent"));
    let state = connect.json["state"].as_str().unwrap().to_owned();

    let done = ann
        .get(&format!(
            "{INTEGRATIONS}/outlook/callback?state={state}&code=ms-code"
        ))
        .await;
    assert_eq!(done.status, 302, "{}", done.text());
    assert_eq!(
        done.headers.get("location").and_then(|v| v.to_str().ok()),
        Some("/calendar/integrations?connected=outlook")
    );
    let list = ann.get(INTEGRATIONS).await;
    let integration = &list.json["items"][0];
    assert_eq!(integration["provider"], "outlook");
    assert_eq!(
        integration["sync_settings"]["email"],
        "outlook@example.test"
    );
    assert_eq!(integration["sync_settings"]["calendar_id"], "calendar");
    let id = integration["id"].as_i64().unwrap();

    mock.lock().unwrap().outlook_events = vec![
        json!({
            "id": "o1",
            "subject": "Project sync",
            "body": {"contentType": "text", "content": "Bring the plan"},
            "location": {"displayName": "Teams"},
            "start": {"dateTime": "2026-03-03T13:00:00", "timeZone": "UTC"},
            "end": {"dateTime": "2026-03-03T14:00:00", "timeZone": "UTC"},
            "isAllDay": false,
            "isCancelled": false
        }),
        json!({
            "id": "o2",
            "subject": "All day thing",
            "start": {"dateTime": "2026-03-05T00:00:00", "timeZone": "UTC"},
            "end": {"dateTime": "2026-03-06T00:00:00", "timeZone": "UTC"},
            "isAllDay": true
        }),
    ];
    let (project_id, task_id) = seed_project(&app, &ann).await;
    seed_entry(
        &app,
        ann.user_id,
        Some(project_id),
        Some(task_id),
        "2026-03-03T08:00:00Z",
        "2026-03-03T09:00:00Z",
        3600,
        "Outlook note",
    )
    .await;
    seed_leave(&app, ann.user_id, "2026-03-09", "2026-03-09").await;

    let first = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["success"], true, "{}", first.json);
    assert_eq!(first.json["proposed"], 1, "{}", first.json);
    assert_eq!(first.json["skipped"], 1, "{}", first.json);
    assert_eq!(first.json["exported"], 2, "{}", first.json);
    {
        let m = mock.lock().unwrap();
        let view = m.find("GET", "/v1.0/me/calendarView").unwrap();
        assert_eq!(view.auth.as_deref(), Some("Bearer oa1"));
        assert_eq!(view.prefer.as_deref(), Some("outlook.timezone=\"UTC\""));
        let posts = m.all("POST", "/v1.0/me/calendars/calendar/events");
        assert_eq!(posts.len(), 2);
        let entry_body: Value = posts
            .iter()
            .map(|c| serde_json::from_str(&c.body).unwrap())
            .find(|b: &Value| b["subject"] == "Harbour - Review")
            .expect("time entry body");
        assert_eq!(entry_body["isAllDay"], false);
        assert_eq!(entry_body["start"]["dateTime"], "2026-03-03T08:00:00");
        assert_eq!(entry_body["start"]["timeZone"], "UTC");
        let leave_body: Value = posts
            .iter()
            .map(|c| serde_json::from_str(&c.body).unwrap())
            .find(|b: &Value| b["subject"] == "Time off: Vacation")
            .expect("leave body");
        assert_eq!(leave_body["isAllDay"], true);
        assert_eq!(leave_body["start"]["dateTime"], "2026-03-09T00:00:00");
        assert_eq!(leave_body["end"]["dateTime"], "2026-03-10T00:00:00");
    }

    let proposals = ann.get(PROPOSALS).await;
    assert_eq!(proposals.json["total"], 1);
    let proposal = &proposals.json["items"][0];
    assert_eq!(proposal["external_id"], "o1");
    assert_eq!(proposal["provider"], "outlook");
    assert_eq!(proposal["location"], "Teams");
    let accepted = ann
        .post(&format!("{PROPOSALS}/{}/accept", proposal["id"]), json!({}))
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.json);
    let notes: String = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT notes FROM time_entries WHERE id = ?1",
                [accepted.json["time_entry_id"].as_i64().unwrap()],
                |x| x.get(0),
            )?)
        })
        .await;
    assert_eq!(notes, "Project sync [outlook:o1]");

    // Second sync updates through PATCH and makes no new events.
    let second = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["exported"], 2, "{}", second.json);
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.count("POST", "/v1.0/me/calendars/calendar/events"), 2);
        assert_eq!(m.count("PATCH", "/v1.0/me/calendars/calendar/events/"), 2);
    }

    // Test connection lists the calendars.
    let test = ann
        .post(&format!("{INTEGRATIONS}/{id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(
        test.json["message"],
        "Connected to Outlook Calendar. Found 1 calendars."
    );
    assert_eq!(test.json["calendars"][0]["id"], "cal1");

    // Expired token: refresh with the stored refresh token, then keep working.
    app.write(move |tx| {
        tx.execute(
            "UPDATE calendar_integrations SET token_expires_at = '2026-03-01T00:00:00Z' WHERE id = ?1",
            [id],
        )?;
        Ok(())
    })
    .await;
    mock.lock().unwrap().outlook_events = vec![];
    let third = ann
        .post(&format!("{INTEGRATIONS}/{id}/sync"), json!({}))
        .await;
    assert_eq!(third.status, 200, "{}", third.json);
    assert_eq!(third.json["success"], true, "{}", third.json);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.outlook_refreshes, 1);
        let refresh_call = m
            .all("POST", "/mytenant/oauth2/v2.0/token")
            .into_iter()
            .find(|c| c.body.contains("grant_type=refresh_token"))
            .expect("refresh call");
        assert!(refresh_call.body.contains("refresh_token=or1"));
        let views = m.all("GET", "/v1.0/me/calendarView");
        let view = views.last().expect("calendar view");
        assert_eq!(view.auth.as_deref(), Some("Bearer oa-refreshed-1"));
    }
    let (refreshed, refresh_token): (String, String) = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT access_token, refresh_token FROM calendar_integrations WHERE id = ?1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )?)
        })
        .await;
    assert!(refreshed.starts_with("sealed:v1:"));
    assert!(token_sealed(&refresh_token));

    // Disconnect removes the row.
    let gone = ann.delete(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(gone.status, 200);
    assert_eq!(ann.get(INTEGRATIONS).await.json["total"], 0);
}

fn token_sealed(value: &str) -> bool {
    value.starts_with("sealed:v1:")
}

#[tokio::test]
async fn ics_file_and_feed_propose_events_once() {
    let app = app().await;
    let ann = app.member().await;

    // A bad feed URL is refused.
    let bad = ann
        .post(
            &format!("{INTEGRATIONS}/ics-feed"),
            json!({"feed_url": "not a url"}),
        )
        .await;
    assert_eq!(bad.status, 400, "{}", bad.json);
    assert!(!bad.json["fields"]["feed_url"].is_null());

    let mock = Arc::new(Mutex::new(Mock {
        ics: caldav_ics(&[
            ("f1", "Feed meeting", "20260303T140000Z", "20260303T150000Z"),
            (
                "f2",
                "Feed follow-up",
                "20260303T150000Z",
                "20260303T163000Z",
            ),
        ]),
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;
    let feed = ann
        .post(
            &format!("{INTEGRATIONS}/ics-feed"),
            json!({
                "feed_url": "https://feed.example.test/feed.ics",
                "calendar_name": "Team feed",
                "default_project_id": null,
                "auto_sync": false
            }),
        )
        .await;
    assert_eq!(feed.status, 200, "{}", feed.json);
    let feed_id = feed.json["integration"]["id"].as_i64().unwrap();
    let test = ann
        .post(&format!("{INTEGRATIONS}/{feed_id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(
        test.json["message"],
        "Read 2 events from the calendar feed."
    );

    let first = ann
        .post(&format!("{INTEGRATIONS}/{feed_id}/sync"), json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.json);
    assert_eq!(first.json["proposed"], 2, "{}", first.json);
    let second = ann
        .post(&format!("{INTEGRATIONS}/{feed_id}/sync"), json!({}))
        .await;
    assert_eq!(second.json["proposed"], 0, "{}", second.json);
    assert_eq!(second.json["skipped"], 2, "{}", second.json);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 2);

    // ICS file upload through a form with a file and the JSON data field.
    let ics_text = caldav_ics(&[
        ("u1", "File meeting", "20260303T160000Z", "20260303T170000Z"),
        ("u2", "All day", "20260305T000000Z", "20260306T000000Z"),
    ]);
    let boundary = "----twbcalsynctest";
    let data = json!({"calendar_name": "Imported file", "auto_sync": false}).to_string();
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"data\"\r\n\r\n{data}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"team.ics\"\r\nContent-Type: text/calendar\r\n\r\n{ics_text}\r\n--{boundary}--\r\n"
    );
    let uploaded = ann
        .send(
            Method::POST,
            &format!("{INTEGRATIONS}/ics-file"),
            &format!("multipart/form-data; boundary={boundary}"),
            body.into_bytes(),
        )
        .await;
    assert_eq!(uploaded.status, 200, "{}", uploaded.text());
    let file_id = uploaded.json["integration"]["id"].as_i64().unwrap();
    assert_eq!(
        uploaded.json["integration"]["sync_settings"]["file_name"],
        "team.ics"
    );
    assert_eq!(
        uploaded.json["integration"]["sync_settings"]["calendar_name"],
        "Imported file"
    );
    let test = ann
        .post(&format!("{INTEGRATIONS}/{file_id}/test"), json!({}))
        .await;
    assert_eq!(test.json["success"], true, "{}", test.json);
    assert_eq!(test.json["message"], "Read 2 events from the ICS file.");
    let synced = ann
        .post(&format!("{INTEGRATIONS}/{file_id}/sync"), json!({}))
        .await;
    assert_eq!(synced.status, 200, "{}", synced.json);
    // u2 is a timed UTC event here (not VALUE=DATE), so both are proposals.
    assert_eq!(synced.json["proposed"], 2, "{}", synced.json);
    let again = ann
        .post(&format!("{INTEGRATIONS}/{file_id}/sync"), json!({}))
        .await;
    assert_eq!(again.json["proposed"], 0);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 4);

    // Uploading without a file is refused for a new connection.
    let empty = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"data\"\r\n\r\n{{}}\r\n--{boundary}--\r\n"
    );
    let boss = app.admin().await;
    let refused = boss
        .send(
            Method::POST,
            &format!("{INTEGRATIONS}/ics-file"),
            &format!("multipart/form-data; boundary={boundary}"),
            empty.into_bytes(),
        )
        .await;
    assert_eq!(refused.status, 400, "{}", refused.text());
    assert!(!refused.json["fields"]["file"].is_null());
}

#[tokio::test]
async fn the_clock_job_syncs_due_connections_only() {
    let app = app().await;
    let ann = app.member().await;
    let mock = Arc::new(Mutex::new(Mock {
        ics: caldav_ics(&[("j1", "Job meeting", "20260303T090000Z", "20260303T100000Z")]),
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;
    let created = ann
        .post(
            &format!("{INTEGRATIONS}/ics-feed"),
            json!({
                "feed_url": "https://feed.example.test/feed.ics",
                "auto_sync": true,
                "sync_interval": 15,
                "lookback_days": 30
            }),
        )
        .await;
    assert_eq!(created.status, 200, "{}", created.json);
    let id = created.json["integration"]["id"].as_i64().unwrap();

    app.run_job("sync_calendar_integrations").await;
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 1);
    assert_eq!(mock.lock().unwrap().count("GET", "/feed.ics"), 1);
    let detail = ann.get(&format!("{INTEGRATIONS}/{id}")).await;
    assert_eq!(detail.json["integration"]["last_sync_status"], "success");
    assert!(detail.json["integration"]["last_sync_at"].is_string());

    // Just synced: the 15 minutes are not over.
    app.run_job("sync_calendar_integrations").await;
    assert_eq!(mock.lock().unwrap().count("GET", "/feed.ics"), 1);

    // 16 minutes later it is due again, and still makes no second proposal.
    app.set_now("2026-03-04T10:16:00Z");
    app.run_job("sync_calendar_integrations").await;
    assert_eq!(mock.lock().unwrap().count("GET", "/feed.ics"), 2);
    assert_eq!(ann.get(PROPOSALS).await.json["total"], 1);

    // Automatic sync off: the job leaves it alone.
    let off = ann
        .put(&format!("{INTEGRATIONS}/{id}"), json!({"auto_sync": false}))
        .await;
    assert_eq!(off.status, 200, "{}", off.json);
    app.set_now("2026-03-04T11:00:00Z");
    app.run_job("sync_calendar_integrations").await;
    assert_eq!(mock.lock().unwrap().count("GET", "/feed.ics"), 2);
}

#[tokio::test]
async fn calendar_settings_are_admin_only_and_secrets_never_come_back() {
    let app = app().await;
    let admin = app.admin().await;
    let ann = app.member().await;

    // A member may not read or save the OAuth app settings.
    assert_eq!(ann.get("/api/v1/settings/calsync").await.status, 403);
    assert_eq!(
        ann.put(
            "/api/v1/settings/calsync",
            json!({"google_calendar_client_id": "mine"})
        )
        .await
        .status,
        403
    );

    let current = admin.get("/api/v1/settings/calsync").await;
    assert_eq!(current.status, 200, "{}", current.json);
    assert_eq!(current.json["google_calendar_client_id"], "");
    assert_eq!(current.json["outlook_calendar_tenant_id"], "");

    let saved = admin
        .put(
            "/api/v1/settings/calsync",
            json!({
                "google_calendar_client_id": "cid",
                "google_calendar_client_secret": "top-secret",
                "outlook_calendar_client_id": "ocid",
                "outlook_calendar_client_secret": "other-secret",
                "outlook_calendar_tenant_id": "common",
                "outlook_email_client_id": "ecid",
                "outlook_email_client_secret": "mail-secret"
            }),
        )
        .await;
    assert_eq!(saved.status, 200, "{}", saved.json);
    let text = saved.text();
    assert!(!text.contains("top-secret"), "{text}");
    assert!(!text.contains("other-secret"), "{text}");
    assert!(!text.contains("mail-secret"), "{text}");
    assert_eq!(saved.json["google_calendar_client_id"], "cid");
    assert_eq!(saved.json["google_calendar_client_secret"], "");
    assert_eq!(saved.json["outlook_email_client_secret"], "");
    assert_eq!(saved.json["outlook_calendar_tenant_id"], "common");

    let (sealed, opened): (String, String) = app
        .read(move |r| {
            let raw: String = r.query_row(
                "SELECT google_calendar_client_secret FROM settings ORDER BY id LIMIT 1",
                [],
                |x| x.get(0),
            )?;
            let open = r.secret_setting("google_calendar_client_secret")?;
            Ok((raw, open))
        })
        .await;
    assert!(sealed.starts_with("sealed:v1:"), "{sealed}");
    assert_eq!(opened, "top-secret");
    let opened: String = app
        .read(|r| r.secret_setting("outlook_email_client_secret"))
        .await;
    assert_eq!(opened, "mail-secret");

    // The saved app opens the Google connect door.
    set_setting(&app, "app_base_url", "https://office.example.test").await;
    let connect = ann.get(&format!("{INTEGRATIONS}/google/connect")).await;
    assert_eq!(connect.status, 200, "{}", connect.json);
    assert!(
        connect.json["authorization_url"]
            .as_str()
            .unwrap()
            .contains("client_id=cid")
    );
}

#[tokio::test]
async fn outlook_email_connector_makes_the_authorisation_url_and_groups_threads() {
    let app = app().await;
    set_setting(&app, "outlook_email_client_id", "ecid").await;
    set_setting(&app, "outlook_email_client_secret", "esecret").await;
    let mock = Arc::new(Mutex::new(Mock {
        messages: vec![
            json!({
                "id": "m1",
                "conversationId": "c1",
                "subject": "Hello",
                "bodyPreview": "First mail",
                "from": {"emailAddress": {"address": "one@example.test"}},
                "toRecipients": [{"emailAddress": {"address": "two@example.test"}}],
                "receivedDateTime": "2026-03-03T09:00:00Z",
                "body": {"contentType": "text", "content": "Full body"}
            }),
            json!({
                "id": "m2",
                "conversationId": "c1",
                "subject": "Re: Hello",
                "bodyPreview": "Answer",
                "from": {"emailAddress": {"address": "two@example.test"}},
                "toRecipients": [{"emailAddress": {"address": "one@example.test"}}],
                "receivedDateTime": "2026-03-03T10:00:00Z",
                "body": {"contentType": "html", "content": "<p>Answer</p>"}
            }),
        ],
        ..Default::default()
    }));
    stand_in(&app, mock.clone()).await;

    let (client_id, client_secret) = app.read(twb_calsync::outlook_email::creds).await;
    assert_eq!(client_id, "ecid");
    assert_eq!(client_secret, "esecret");
    let url = twb_calsync::outlook_email::authorization_url(
        &client_id,
        "https://office.example.test/callback",
        "st",
    );
    assert!(url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?"));
    assert!(url.contains("Mail.Read"));
    assert!(url.contains("state=st"));

    let tokens = twb_calsync::outlook_email::exchange_code(
        &app.app,
        &client_id,
        &client_secret,
        "code",
        "https://office.example.test/callback",
    )
    .await
    .expect("tokens");
    assert_eq!(tokens.access_token, "oa1");
    assert_eq!(tokens.refresh_token.as_deref(), Some("or1"));

    let test = twb_calsync::outlook_email::test_connection(&app.app, &tokens.access_token)
        .await
        .expect("test");
    assert_eq!(test, "Outlook OK (outlook@example.test)");

    let threads = twb_calsync::outlook_email::list_recent_threads(&app.app, "oa1", 25)
        .await
        .expect("threads");
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, "c1");
    assert_eq!(threads[0].messages.len(), 2);
    assert_eq!(
        threads[0].messages[0].body_text.as_deref(),
        Some("Full body")
    );
    assert_eq!(threads[0].messages[1].body_text, None);
    assert_eq!(threads[0].participants.len(), 2);
    let call = mock
        .lock()
        .unwrap()
        .find("GET", "/v1.0/me/messages")
        .cloned()
        .unwrap();
    assert_eq!(call.auth.as_deref(), Some("Bearer oa1"));
}
