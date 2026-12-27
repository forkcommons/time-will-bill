//! CalDAV: discovery, event search and PUT/DELETE of events, as the old `caldav_calendar` connector.
//! No external server library: a CalDAV server speaks small XML bodies and iCalendar text.

use twb_core::axum::http::StatusCode;
use twb_core::{App, Error, Instant, Result, http};

use crate::ical::{self, ICalEvent};
use crate::net::{self, FetchedEvent};
use crate::rules::caldav_utc;

const DAV_NS: &str = "DAV:";
const CALDAV_NS: &str = "urn:ietf:params:xml:ns:caldav";

#[derive(Debug, Clone)]
pub struct Creds {
    pub username: String,
    pub password: String,
    /// The certificate an administrator approved for this server, by SHA-256 fingerprint.
    pub trusted_cert_fingerprint: Option<String>,
    /// The `host:port` that approval belongs to. The pin is only used for that address.
    pub trusted_cert_address: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CalDavCalendar {
    pub href: String,
    pub name: String,
}

fn bad_reply(message: &str) -> Error {
    Error::new(StatusCode::BAD_GATEWAY, "caldav_failed", message)
}

/// Makes a URL end with `/`, keeping any query and fragment.
pub fn ensure_trailing_slash(url: &str) -> String {
    if url.is_empty() || url.contains('?') || url.contains('#') || url.ends_with('/') {
        url.to_owned()
    } else {
        format!("{url}/")
    }
}

/// Joins a server answer href to the address that was asked.
pub fn join_url(base: &str, href: &str) -> Option<String> {
    let base = ensure_trailing_slash(base);
    url::Url::parse(&base)
        .ok()?
        .join(href)
        .ok()
        .map(|u| u.to_string())
}

fn pin_for(creds: &Creds, url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let fingerprint = creds.trusted_cert_fingerprint.as_deref()?;
    let address = creds.trusted_cert_address.as_deref()?;
    let here = crate::rules::address_key(url)?;
    if here == address.to_ascii_lowercase() {
        Some(fingerprint.to_owned())
    } else {
        None
    }
}

async fn certificate_failure(app: &App, url: &str, pinned: bool) -> Error {
    let address =
        crate::rules::address_key(url).unwrap_or_else(|| "the calendar server".to_owned());
    match http::probe_certificate(app, url).await {
        Ok(probe) => {
            let message = if pinned {
                format!(
                    "The certificate of the calendar server {address} changed. New SHA-256 fingerprint: {}. Ask an administrator to approve this certificate.",
                    probe.fingerprint
                )
            } else {
                format!(
                    "The certificate of the calendar server {address} is not trusted. SHA-256 fingerprint: {}. Ask an administrator to approve this certificate.",
                    probe.fingerprint
                )
            };
            Error::new(StatusCode::BAD_GATEWAY, "caldav_certificate", message)
        }
        Err(e) => e,
    }
}

async fn dav_request(
    app: &App,
    creds: &Creds,
    method: http::Method,
    url: &str,
    headers: &[(&str, &str)],
    content_type: Option<&str>,
    body: Option<&[u8]>,
) -> Result<http::Reply> {
    let pin =
        match pin_for(creds, url) {
            Some(raw) => Some(http::normalize_fingerprint(&raw).ok_or_else(|| {
                Error::internal("the kept certificate fingerprint cannot be read")
            })?),
            None => None,
        };
    let result = net::send_with_retry(app, || {
        let mut request = http::Request::new(method.clone(), url)
            .header("user-agent", "TimeWillBill-CalDAV/1.0")
            .header(
                "authorization",
                net::basic_auth(&creds.username, &creds.password),
            );
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some(bytes) = body {
            request = request.body(
                content_type.unwrap_or("application/xml; charset=utf-8"),
                bytes.to_vec(),
            );
        }
        request.pinned_certificate = pin.clone();
        request
    })
    .await;
    match result {
        Err(e) if e.code == "outside_tls_certificate" => {
            Err(certificate_failure(app, url, pin.is_some()).await)
        }
        other => other,
    }
}

fn status_error(what: &str, status: u16) -> Error {
    match status {
        401 => bad_reply(
            "The CalDAV server refused the sign-in (HTTP 401). Check the username and password.",
        ),
        403 => bad_reply(
            "The CalDAV server refused permission (HTTP 403). Check the rights on this calendar.",
        ),
        404 => bad_reply(&format!("The CalDAV {what} was not found (HTTP 404).")),
        429 => bad_reply("The CalDAV server asked to slow down (HTTP 429). Try again later."),
        _ => bad_reply(&format!("CalDAV server returned HTTP {status} for {what}.")),
    }
}

async fn propfind(app: &App, creds: &Creds, url: &str, body: &str, depth: &str) -> Result<String> {
    let reply = dav_request(
        app,
        creds,
        http::Method::from_bytes(b"PROPFIND").map_err(Error::internal)?,
        url,
        &[("depth", depth)],
        Some("application/xml; charset=utf-8"),
        Some(body.as_bytes()),
    )
    .await?;
    if !reply.ok() {
        return Err(status_error("PROPFIND", reply.status));
    }
    let text = reply.text();
    if text.trim().is_empty() {
        return Err(bad_reply(&format!(
            "Empty response from PROPFIND request to {url}"
        )));
    }
    Ok(text)
}

async fn report(app: &App, creds: &Creds, url: &str, body: &str, depth: &str) -> Result<String> {
    let reply = dav_request(
        app,
        creds,
        http::Method::from_bytes(b"REPORT").map_err(Error::internal)?,
        url,
        &[("depth", depth)],
        Some("application/xml; charset=utf-8"),
        Some(body.as_bytes()),
    )
    .await?;
    if !reply.ok() {
        return Err(status_error("REPORT", reply.status));
    }
    let text = reply.text();
    if text.trim().is_empty() {
        return Ok(format!("<multistatus xmlns=\"{DAV_NS}\"/>"));
    }
    Ok(text)
}

/// The three PROPFINDs of the old discovery: principal, calendar home, calendars.
pub async fn discover_calendars(
    app: &App,
    creds: &Creds,
    server_url: &str,
) -> Result<Vec<CalDavCalendar>> {
    let server_url = ensure_trailing_slash(server_url);

    let principal_body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\
         <d:propfind xmlns:d=\"{DAV_NS}\"><d:prop><d:current-user-principal/></d:prop></d:propfind>"
    );
    let root = propfind(app, creds, &server_url, &principal_body, "0").await?;
    let principal_href = match ical::xml_href_under(&root, "current-user-principal") {
        Some(href) => href,
        None => {
            // RFC 6764: when the server gives no principal, ask the host's well-known CalDAV address.
            let origin = url::Url::parse(&server_url)
                .ok()
                .map(|u| {
                    let mut base = u;
                    base.set_path("/.well-known/caldav");
                    base.set_query(None);
                    base.set_fragment(None);
                    base.to_string()
                })
                .ok_or_else(|| bad_reply("The CalDAV server address cannot be read."))?;
            let well_known = propfind(app, creds, &origin, &principal_body, "0").await?;
            ical::xml_href_under(&well_known, "current-user-principal").ok_or_else(|| {
                bad_reply("Could not discover current-user-principal from CalDAV server. The server may not support CalDAV or the credentials may be incorrect.")
            })?
        }
    };
    let principal_url = join_url(&server_url, &principal_href).ok_or_else(|| {
        bad_reply("The CalDAV server gave a principal address that cannot be read.")
    })?;

    let home_body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\
         <d:propfind xmlns:d=\"{DAV_NS}\" xmlns:cs=\"{CALDAV_NS}\">\
         <d:prop><cs:calendar-home-set/></d:prop></d:propfind>"
    );
    let root = propfind(app, creds, &principal_url, &home_body, "0").await?;
    let home_href = ical::xml_href_under(&root, "calendar-home-set").ok_or_else(|| {
        bad_reply(
            "Could not discover calendar-home-set from CalDAV server. The server may not support CalDAV or the credentials may be incorrect.",
        )
    })?;
    let home_url = join_url(&server_url, &home_href)
        .ok_or_else(|| bad_reply("The CalDAV server gave a calendar home that cannot be read."))?;

    let list_body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\
         <d:propfind xmlns:d=\"{DAV_NS}\" xmlns:cs=\"{CALDAV_NS}\">\
         <d:prop><d:displayname/><d:resourcetype/></d:prop></d:propfind>"
    );
    let root = propfind(app, creds, &home_url, &list_body, "1").await?;
    let mut calendars = Vec::new();
    for response in ical::xml_elements(&root, "response") {
        let Some(href) = ical::xml_inner(&response, "href")
            .map(|h| ical::xml_unescape(&h).trim().to_owned())
            .filter(|h| !h.is_empty())
        else {
            continue;
        };
        let mut found = false;
        let mut displayname: Option<String> = None;
        for prop in ical::xml_elements(&response, "prop") {
            let Some(res_type) = ical::xml_inner(&prop, "resourcetype") else {
                continue;
            };
            if ical::xml_elements(&res_type, "calendar").is_empty() {
                continue;
            }
            found = true;
            if let Some(name) = ical::xml_inner(&prop, "displayname") {
                let text = ical::xml_unescape(&name).trim().to_owned();
                if !text.is_empty() {
                    displayname = Some(text);
                }
            }
            break;
        }
        if !found {
            continue;
        }
        let Some(absolute) = join_url(&server_url, &href) else {
            continue;
        };
        calendars.push(CalDavCalendar {
            href: absolute,
            name: displayname.unwrap_or_else(|| href.clone()),
        });
    }
    Ok(calendars)
}

fn to_fetched(event: &ICalEvent) -> Option<FetchedEvent> {
    let title = if event.summary.trim().is_empty() {
        "Imported Calendar Event".to_owned()
    } else {
        event.summary.clone()
    };
    let description = (!event.description.trim().is_empty()).then(|| event.description.clone());
    let location = (!event.location.trim().is_empty()).then(|| event.location.clone());
    if event.all_day {
        let start_date = event.start_date?;
        let end_date = event.end_date_exclusive?;
        let start = net::date_start_utc(start_date)?;
        let end = net::date_start_utc(end_date)?;
        return Some(FetchedEvent {
            external_id: event.external_id(),
            title,
            description,
            location,
            start,
            end,
            all_day: true,
        });
    }
    let start = event.start?;
    let end = event.end?;
    Some(FetchedEvent {
        external_id: event.external_id(),
        title,
        description,
        location,
        start,
        end,
        all_day: false,
    })
}

/// The VEVENTs of a calendar between two moments, with a `calendar-query` REPORT. The server is
/// asked to expand repeating events into instances (`CALDAV:expand`, RFC 4791 9.6.5), so a moved
/// instance has the same `RECURRENCE-ID` as before and a deleted instance is simply absent.
pub async fn fetch_events(
    app: &App,
    creds: &Creds,
    calendar_url: &str,
    time_min: Instant,
    time_max: Instant,
    identity: Option<&str>,
) -> Result<net::FetchResult> {
    if time_max <= time_min {
        return Err(Error::invalid("time_max_utc must be after time_min_utc"));
    }
    let calendar_url = ensure_trailing_slash(calendar_url);
    let start = caldav_utc(time_min);
    let end = caldav_utc(time_max);
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\
         <c:calendar-query xmlns:d=\"{DAV_NS}\" xmlns:c=\"{CALDAV_NS}\">\
         <d:prop><d:getetag/><c:calendar-data>\
         <c:expand start=\"{start}\" end=\"{end}\"/>\
         </c:calendar-data></d:prop>\
         <c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\">\
         <c:time-range start=\"{start}\" end=\"{end}\"/>\
         </c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"
    );
    let root = report(app, creds, &calendar_url, &body, "1").await?;
    let mut events = Vec::new();
    for response in ical::xml_elements(&root, "response") {
        let Some(data) = ical::xml_inner(&response, "calendar-data") else {
            continue;
        };
        let ics = ical::xml_unescape(&data);
        for event in ical::parse_ical(&ics) {
            if event.is_cancelled() || event.is_declined_for(identity) {
                continue;
            }
            if let Some(fetched) = to_fetched(&event) {
                events.push(fetched);
            }
        }
    }
    Ok(net::FetchResult::full(events))
}

fn standard_href(calendar_url: &str, uid: &str) -> String {
    let base = ensure_trailing_slash(calendar_url);
    format!("{base}{uid}.ics")
}

fn resolve_href(calendar_url: &str, uid: &str, href: Option<&str>) -> String {
    let standard = standard_href(calendar_url, uid);
    let Some(href) = href.map(str::trim).filter(|h| !h.is_empty()) else {
        return standard;
    };
    if href.starts_with("http://") || href.starts_with("https://") {
        let (Ok(event), Ok(cal)) = (
            url::Url::parse(href),
            url::Url::parse(&ensure_trailing_slash(calendar_url)),
        ) else {
            return standard;
        };
        if event.scheme() == cal.scheme()
            && event.host_str() == cal.host_str()
            && event.port() == cal.port()
        {
            href.to_owned()
        } else {
            standard
        }
    } else {
        join_url(calendar_url, href).unwrap_or(standard)
    }
}

/// PUTs the iCalendar text of an event. A 404 on a stored href makes one more try at the standard URL.
/// Redirects are followed by `core::http`. Returns `false` when the server refused the event.
pub async fn create_or_update_event(
    app: &App,
    creds: &Creds,
    calendar_url: &str,
    uid: &str,
    ical_content: &str,
    event_href: Option<&str>,
) -> Result<bool> {
    let calendar_url = ensure_trailing_slash(calendar_url);
    let standard = standard_href(&calendar_url, uid);
    let event_url = resolve_href(&calendar_url, uid, event_href);
    let reply = dav_request(
        app,
        creds,
        http::Method::PUT,
        &event_url,
        &[],
        Some("text/calendar; charset=utf-8"),
        Some(ical_content.as_bytes()),
    )
    .await?;
    if reply.ok() {
        return Ok(true);
    }
    if reply.status == 404 && event_href.is_some() && event_url != standard {
        let retry = dav_request(
            app,
            creds,
            http::Method::PUT,
            &standard,
            &[],
            Some("text/calendar; charset=utf-8"),
            Some(ical_content.as_bytes()),
        )
        .await?;
        return match retry.status {
            200..=299 => Ok(true),
            401 | 403 | 429 => Err(status_error("PUT", retry.status)),
            _ => Ok(false),
        };
    }
    match reply.status {
        401 | 403 | 429 => Err(status_error("PUT", reply.status)),
        _ => Ok(false),
    }
}

pub async fn delete_event(
    app: &App,
    creds: &Creds,
    calendar_url: &str,
    uid: &str,
    event_href: Option<&str>,
) -> Result<bool> {
    let url = resolve_href(calendar_url, uid, event_href);
    let reply = dav_request(app, creds, http::Method::DELETE, &url, &[], None, None).await?;
    if matches!(reply.status, 401 | 403 | 429) {
        return Err(status_error("DELETE", reply.status));
    }
    Ok(reply.ok() || reply.status == 404)
}
