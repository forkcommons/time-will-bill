//! iCalendar and the tiny bit of XML that CalDAV replies need. No libraries: the formats used here
//! are small and fixed.

use twb_core::{Date, Instant};

use crate::rules::{caldav_utc, parse_duration, parse_instant};

/// One parsed VEVENT.
#[derive(Debug, Clone, PartialEq)]
pub struct ICalEvent {
    pub uid: String,
    pub recurrence_id: Option<String>,
    pub summary: String,
    pub description: String,
    pub location: String,
    pub all_day: bool,
    /// `STATUS` value, uppercase (`CANCELLED` for a cancelled meeting).
    pub status: Option<String>,
    /// `ATTENDEE` lines: address and `PARTSTAT`.
    pub attendees: Vec<Attendee>,
    /// Timed events: start and end in UTC.
    pub start: Option<Instant>,
    pub end: Option<Instant>,
    /// All-day events: first day and the day after the last.
    pub start_date: Option<Date>,
    pub end_date_exclusive: Option<Date>,
}

/// One `ATTENDEE` of a VEVENT.
#[derive(Debug, Clone, PartialEq)]
pub struct Attendee {
    /// Without the `mailto:` prefix.
    pub address: String,
    pub partstat: Option<String>,
}

impl ICalEvent {
    /// The id used to remember an imported event. Two instances of a series differ by `RECURRENCE-ID`.
    pub fn external_id(&self) -> String {
        match &self.recurrence_id {
            Some(rid) => format!("{}#{rid}", self.uid),
            None => self.uid.clone(),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("CANCELLED"))
    }

    /// A meeting this person said no to (`PARTSTAT=DECLINED` on their attendee line).
    pub fn is_declined_for(&self, identity: Option<&str>) -> bool {
        let Some(who) = identity.map(str::trim).filter(|w| !w.is_empty()) else {
            return false;
        };
        self.attendees.iter().any(|a| {
            a.address.eq_ignore_ascii_case(who)
                && a.partstat
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case("DECLINED"))
        })
    }
}

struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

fn unescape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(',') => out.push(','),
            Some(';') => out.push(';'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn parse_content_line(line: &str) -> Option<Prop> {
    // The first colon that is not inside quotes separates the name and parameters from the value.
    let mut quoted = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let left = &line[..colon];
    let value = line[colon + 1..].to_owned();
    let mut parts = left.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let mut params = Vec::new();
    for part in parts {
        if let Some((k, v)) = part.split_once('=') {
            params.push((
                k.trim().to_ascii_uppercase(),
                v.trim().trim_matches('"').to_owned(),
            ));
        }
    }
    Some(Prop {
        name,
        params,
        value,
    })
}

fn param<'a>(p: &'a Prop, name: &str) -> Option<&'a str> {
    p.params
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn parse_date_value(text: &str) -> Option<Date> {
    let t = text.trim();
    if t.len() != 8 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Date::parse(&format!("{}-{}-{}", &t[0..4], &t[4..6], &t[6..8])).ok()
}

/// Unfolds the lines of an iCalendar text (a line that starts with a space or tab continues the one before).
pub fn unfold(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw in normalized.split('\n') {
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        lines.push(raw.to_owned());
    }
    lines
}

/// Reads every VEVENT of an iCalendar text.
pub fn parse_ical(text: &str) -> Vec<ICalEvent> {
    let mut events = Vec::new();
    let mut current: Option<Vec<Prop>> = None;
    let mut in_alarm = false;
    for line in unfold(text) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if current.is_none() && upper.starts_with("BEGIN:VEVENT") {
            current = Some(Vec::new());
            in_alarm = false;
            continue;
        }
        if current.is_some() && upper.starts_with("BEGIN:VALARM") {
            in_alarm = true;
            continue;
        }
        if current.is_some() && upper.starts_with("END:VALARM") {
            in_alarm = false;
            continue;
        }
        if current.is_some() && upper.starts_with("END:VEVENT") {
            if let Some(props) = current.take()
                && let Some(event) = build_event(&props)
            {
                events.push(event);
            }
            continue;
        }
        if in_alarm {
            continue;
        }
        if let Some(props) = current.as_mut()
            && let Some(prop) = parse_content_line(trimmed)
        {
            props.push(prop);
        }
    }
    events
}

fn attendee_of(prop: &Prop) -> Attendee {
    let raw = prop.value.trim();
    let address = raw
        .strip_prefix("mailto:")
        .or_else(|| raw.strip_prefix("MAILTO:"))
        .unwrap_or(raw)
        .trim()
        .to_owned();
    Attendee {
        address,
        partstat: param(prop, "PARTSTAT").map(|p| p.to_ascii_uppercase()),
    }
}

fn build_event(props: &[Prop]) -> Option<ICalEvent> {
    let get =
        |name: &str| -> Option<&Prop> { props.iter().find(|p| p.name.eq_ignore_ascii_case(name)) };
    let uid = get("UID")
        .map(|p| p.value.trim().to_owned())
        .filter(|u| !u.is_empty())?;
    let summary = get("SUMMARY")
        .map(|p| unescape_text(&p.value).trim().to_owned())
        .unwrap_or_default();
    let description = get("DESCRIPTION")
        .map(|p| unescape_text(&p.value).trim().to_owned())
        .unwrap_or_default();
    let location = get("LOCATION")
        .map(|p| unescape_text(&p.value).trim().to_owned())
        .unwrap_or_default();
    let status = get("STATUS").map(|p| p.value.trim().to_ascii_uppercase());
    let attendees: Vec<Attendee> = props
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case("ATTENDEE"))
        .map(attendee_of)
        .collect();
    let recurrence_id = get("RECURRENCE-ID").map(|p| {
        let raw = p.value.trim().to_owned();
        match parse_instant(&raw, param(p, "TZID")) {
            Some(instant) => caldav_utc(instant),
            None => raw,
        }
    });

    let start_prop = get("DTSTART")?;
    let start_is_date = param(start_prop, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"))
        || parse_date_value(&start_prop.value).is_some();
    if start_is_date {
        let start_date = parse_date_value(&start_prop.value)?;
        let end_date = if let Some(end) = get("DTEND") {
            parse_date_value(&end.value).unwrap_or_else(|| start_date.add_days(1))
        } else if let Some(dur) = get("DURATION").and_then(|p| parse_duration(&p.value)) {
            start_date.add_days((dur / 86400).max(1))
        } else {
            start_date.add_days(1)
        };
        return Some(ICalEvent {
            uid,
            recurrence_id,
            summary,
            description,
            location,
            all_day: true,
            status,
            attendees,
            start: None,
            end: None,
            start_date: Some(start_date),
            end_date_exclusive: Some(end_date.max(start_date.add_days(1))),
        });
    }

    let start = parse_instant(&start_prop.value, param(start_prop, "TZID"))?;
    let end = if let Some(end_prop) = get("DTEND") {
        parse_instant(&end_prop.value, param(end_prop, "TZID"))?
    } else {
        let secs = get("DURATION").and_then(|p| parse_duration(&p.value))?;
        start.add_seconds(secs)
    };
    if end <= start {
        return None;
    }
    Some(ICalEvent {
        uid,
        recurrence_id,
        summary,
        description,
        location,
        all_day: false,
        status,
        attendees,
        start: Some(start),
        end: Some(end),
        start_date: None,
        end_date_exclusive: None,
    })
}

/// Folds a content line at 75 octets, as RFC 5545 asks, without cutting a UTF-8 character.
fn fold(line: &str) -> String {
    const LIMIT: usize = 75;
    if line.len() <= LIMIT {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut used = 0usize;
    for ch in line.chars() {
        let bytes = ch.len_utf8();
        if used + bytes > LIMIT {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(ch);
        used += bytes;
    }
    out
}

fn stamp_utc(instant: Instant) -> String {
    caldav_utc(instant)
}

/// iCalendar text of one event, as the old `_generate_icalendar_event` made it.
#[allow(clippy::too_many_arguments)]
pub fn generate_ical_event(
    uid: &str,
    title: &str,
    description: &str,
    start: Instant,
    end: Instant,
    created: Instant,
    updated: Instant,
    all_day: Option<(Date, Date)>,
) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "PRODID:-//Time Will Bill//CalDAV Integration//EN".to_owned(),
        "VERSION:2.0".to_owned(),
        "CALSCALE:GREGORIAN".to_owned(),
        "BEGIN:VEVENT".to_owned(),
        format!("UID:{uid}"),
        format!("SUMMARY:{}", escape_text(title)),
        format!("DESCRIPTION:{}", escape_text(description)),
    ];
    match all_day {
        Some((first, last_exclusive)) => {
            lines.push(format!(
                "DTSTART;VALUE=DATE:{}",
                crate::rules::ical_date(first)
            ));
            lines.push(format!(
                "DTEND;VALUE=DATE:{}",
                crate::rules::ical_date(last_exclusive)
            ));
        }
        None => {
            lines.push(format!("DTSTART:{}", stamp_utc(start)));
            lines.push(format!("DTEND:{}", stamp_utc(end)));
        }
    }
    lines.push(format!("DTSTAMP:{}", stamp_utc(Instant::now())));
    lines.push(format!("CREATED:{}", stamp_utc(created)));
    lines.push(format!("LAST-MODIFIED:{}", stamp_utc(updated)));
    lines.push("STATUS:CONFIRMED".to_owned());
    lines.push("TRANSP:OPAQUE".to_owned());
    lines.push("END:VEVENT".to_owned());
    lines.push("END:VCALENDAR".to_owned());
    lines
        .iter()
        .map(|l| fold(l))
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n"
}

// ---- XML helpers for CalDAV ----

pub fn xml_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(c) = decoded {
            out.push(c);
        } else {
            out.push('&');
            out.push_str(entity);
            out.push(';');
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Start and end of the opening tag at `from` (which must point at `<`): the position after `>`,
/// the local name, and whether it ends with `/>`.
fn open_tag(xml: &str, from: usize) -> Option<(usize, String, bool)> {
    let bytes = xml.as_bytes();
    if from >= bytes.len() || bytes[from] != b'<' {
        return None;
    }
    let mut i = from + 1;
    if i < bytes.len() && matches!(bytes[i], b'!' | b'?' | b'/') {
        return None;
    }
    let name_start = i;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/'
    {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let name = &xml[name_start..i];
    let local = name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase();
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            let self_closing = xml[from..=i]
                .trim_end_matches('>')
                .trim_end()
                .ends_with('/');
            return Some((i + 1, local, self_closing));
        }
        i += 1;
    }
    None
}

/// The inside of every element with this local name, in order.
pub fn xml_elements(xml: &str, local: &str) -> Vec<String> {
    let want = local.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find('<') {
        let start = pos + rel;
        let Some((after_open, name, self_closing)) = open_tag(xml, start) else {
            pos = start + 1;
            continue;
        };
        if name != want {
            pos = after_open;
            continue;
        }
        if self_closing {
            out.push(String::new());
            pos = after_open;
            continue;
        }
        // Find the matching close, counting nested elements with the same name.
        let mut depth = 1usize;
        let mut scan = after_open;
        let mut close_start = None;
        while let Some(rel2) = xml[scan..].find('<') {
            let at = scan + rel2;
            if xml[at..].starts_with("</") {
                let name_end = xml[at + 2..]
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .map(|n| at + 2 + n)
                    .unwrap_or(xml.len());
                let closing = xml[at + 2..name_end]
                    .rsplit(':')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if closing == want {
                    depth -= 1;
                    if depth == 0 {
                        close_start = Some(at);
                        break;
                    }
                }
                scan = xml[name_end..]
                    .find('>')
                    .map(|n| name_end + n + 1)
                    .unwrap_or(xml.len());
            } else if let Some((next, inner_name, inner_self)) = open_tag(xml, at) {
                if inner_name == want && !inner_self {
                    depth += 1;
                }
                scan = next;
            } else {
                scan = at + 1;
            }
        }
        let Some(close) = close_start else {
            break;
        };
        out.push(xml[after_open..close].to_owned());
        pos = xml[close..]
            .find('>')
            .map(|n| close + n + 1)
            .unwrap_or(xml.len());
    }
    out
}

/// The inside of the first element with this local name.
pub fn xml_inner(xml: &str, local: &str) -> Option<String> {
    xml_elements(xml, local).into_iter().next()
}

/// The DAV:href inside a named property, as the old `_find_href`.
pub fn xml_href_under(xml: &str, prop_local: &str) -> Option<String> {
    for prop in xml_elements(xml, "prop") {
        for el in xml_elements(&prop, prop_local) {
            if let Some(href) = xml_inner(&el, "href") {
                let text = xml_unescape(&href).trim().to_owned();
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icalendar_event_is_read_and_written() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:abc@test\r\nSUMMARY:Team meeting\r\nDTSTART:20260304T100000Z\r\nDTEND:20260304T110000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse_ical(ics);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].summary, "Team meeting");
        assert_eq!(events[0].start.map(Instant::unix), Some(1772618400));
        let out = generate_ical_event(
            "timetracker-1@timetracker.local",
            "Work",
            "Notes",
            events[0].start.unwrap(),
            events[0].end.unwrap(),
            Instant::from_unix(1772618400),
            Instant::from_unix(1772618400),
            None,
        );
        assert!(out.contains("DTSTART:20260304T100000Z"));
        assert!(out.contains("SUMMARY:Work"));
        assert!(!out.contains("METHOD:"));
        let back = parse_ical(&out);
        assert_eq!(back[0].summary, "Work");
    }

    #[test]
    fn a_long_text_folds_at_75_octets_and_has_no_method() {
        let long = "Café ".repeat(40);
        let out = generate_ical_event(
            "uid-1@example.test",
            "Title",
            &long,
            Instant::from_unix(1772618400),
            Instant::from_unix(1772622000),
            Instant::from_unix(1772618400),
            Instant::from_unix(1772618400),
            None,
        );
        assert!(!out.contains("METHOD:"));
        for line in out.replace("\r\n", "\n").split('\n') {
            assert!(line.len() <= 75, "line is {} octets: {line}", line.len());
        }
        // Unfolding gives the text back, with its accents intact.
        let back = parse_ical(&out);
        assert_eq!(back.len(), 1);
        assert!(back[0].description.starts_with("Café Café"));
    }

    #[test]
    fn all_day_and_duration_events_are_read() {
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART;VALUE=DATE:20260309\nDTEND;VALUE=DATE:20260311\nSUMMARY:Leave\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nDTSTART:20260304T100000Z\nDURATION:PT1H30M\nSUMMARY:Call\nEND:VEVENT\nEND:VCALENDAR\n";
        let events = parse_ical(ics);
        assert_eq!(events.len(), 2);
        assert!(events[0].all_day);
        assert_eq!(
            events[0].start_date.map(|d| d.to_string()).as_deref(),
            Some("2026-03-09")
        );
        assert_eq!(
            events[1]
                .end
                .unwrap()
                .seconds_since(events[1].start.unwrap()),
            5400
        );
    }

    #[test]
    fn xml_elements_find_nested_tags() {
        let xml = "<d:multistatus xmlns:d=\"DAV:\"><d:response><d:href>/cal/a.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response><d:response><d:href>/cal/b.ics</d:href></d:response></d:multistatus>";
        let responses = xml_elements(xml, "response");
        assert_eq!(responses.len(), 2);
        assert_eq!(
            xml_inner(&responses[0], "href").as_deref(),
            Some("/cal/a.ics")
        );
        assert!(responses[0].contains("calendar-data"));
        assert_eq!(xml_elements(xml, "calendar-data").len(), 1);
    }
}
