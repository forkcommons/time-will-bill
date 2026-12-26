//! Reading an ICS file or an ICS feed (a URL that answers with iCalendar text).

use twb_core::axum::http::StatusCode;
use twb_core::{App, Error, Result, http};

use crate::ical::{self, ICalEvent};
use crate::net::{self, FetchedEvent};

/// Fetches the text of an ICS feed.
pub async fn fetch_feed(app: &App, url: &str) -> Result<String> {
    let reply = crate::net::send_with_retry(app, || {
        http::Request::get(url).header("accept", "text/calendar, */*")
    })
    .await?;
    if !reply.ok() {
        return Err(Error::new(
            StatusCode::BAD_GATEWAY,
            "ics_feed_failed",
            format!("The calendar feed returned HTTP {}.", reply.status),
        ));
    }
    let text = reply.text();
    if text.trim().is_empty() {
        return Err(Error::new(
            StatusCode::BAD_GATEWAY,
            "ics_feed_failed",
            "The calendar feed is empty.",
        ));
    }
    Ok(text)
}

/// Reads uploaded or fetched ICS text into the common event shape. Cancelled meetings and meetings
/// this person declined are left out.
pub fn read_events(text: &str, identity: Option<&str>) -> Vec<FetchedEvent> {
    ical::parse_ical(text)
        .iter()
        .filter(|event| !event.is_cancelled() && !event.is_declined_for(identity))
        .filter_map(to_fetched)
        .collect()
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
        let start = net::date_start_utc(event.start_date?)?;
        let end = net::date_start_utc(event.end_date_exclusive?)?;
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
    Some(FetchedEvent {
        external_id: event.external_id(),
        title,
        description,
        location,
        start: event.start?,
        end: event.end?,
        all_day: false,
    })
}
