//! The rules of calendar sync: providers, sync directions, settings and their checks.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::serde_json::{Value, json};
use twb_core::{Date, Error, Instant, Result};

/// The calendar providers the program talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "CalendarProvider")]
pub enum Provider {
    Google,
    Outlook,
    Caldav,
    IcsFile,
    IcsFeed,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Outlook => "outlook",
            Provider::Caldav => "caldav",
            Provider::IcsFile => "ics_file",
            Provider::IcsFeed => "ics_feed",
        }
    }

    /// Accepts the names of the old program too (`google_calendar`, `caldav_calendar`, ...).
    pub fn parse(text: &str) -> Option<Provider> {
        let name = text.trim().to_ascii_lowercase();
        Some(match name.as_str() {
            "google" | "google_calendar" | "google_calendar_connector" => Provider::Google,
            "outlook" | "outlook_calendar" => Provider::Outlook,
            "caldav" | "caldav_calendar" => Provider::Caldav,
            "ics_file" | "ics" => Provider::IcsFile,
            "ics_feed" | "ics_url" => Provider::IcsFeed,
            _ => return None,
        })
    }

    /// A short name used in the notes of imported time entries: `[gcal:...]`, `[caldav:...]`.
    pub fn marker(self) -> &'static str {
        match self {
            Provider::Google => "gcal",
            Provider::Outlook => "outlook",
            Provider::Caldav => "caldav",
            Provider::IcsFile | Provider::IcsFeed => "ics",
        }
    }

    /// Whether the program may write to this calendar.
    pub fn can_write(self) -> bool {
        !matches!(self, Provider::IcsFile | Provider::IcsFeed)
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Google => "Google Calendar",
            Provider::Outlook => "Outlook Calendar",
            Provider::Caldav => "CalDAV",
            Provider::IcsFile => "ICS file",
            Provider::IcsFeed => "ICS feed",
        }
    }
}

/// How data flows between the calendar and Time Will Bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "SyncDirection")]
pub enum Direction {
    /// Calendar → Time Will Bill (meetings become proposed hours).
    Import,
    /// Time Will Bill → Calendar (time entries and approved leave).
    Export,
    /// Both ways.
    Both,
}

impl Direction {
    /// The names the old CalDAV setup page and the old database used.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Import => "calendar_to_time_tracker",
            Direction::Export => "time_tracker_to_calendar",
            Direction::Both => "bidirectional",
        }
    }

    /// Accepts the names of the old CalDAV page and of the old Google connector (`import`, `export`, `both`).
    pub fn parse(text: &str) -> Option<Direction> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "calendar_to_time_tracker" | "import" | "time_to_calendar" => Direction::Import,
            "time_tracker_to_calendar" | "export" | "calendar_to_time" => Direction::Export,
            "bidirectional" | "both" => Direction::Both,
            _ => return None,
        })
    }

    pub fn includes_import(self) -> bool {
        matches!(self, Direction::Import | Direction::Both)
    }

    pub fn includes_export(self) -> bool {
        matches!(self, Direction::Export | Direction::Both)
    }
}

pub const DIRECTIONS: &[&str] = &[
    "calendar_to_time_tracker",
    "time_tracker_to_calendar",
    "bidirectional",
];

pub const LOOKBACK_MIN: i64 = 1;
pub const LOOKBACK_MAX: i64 = 365;
pub const LOOKAHEAD_DEFAULT: i64 = 7;
pub const SYNC_INTERVAL_MIN: i64 = 15;
pub const SYNC_INTERVAL_MAX: i64 = 1440;
pub const SYNC_INTERVAL_DEFAULT: i64 = 60;
pub const LOOKBACK_DEFAULT: i64 = 90;
pub const MAX_DAYS_BACK: i64 = 30;

/// The smallest Google scopes that cover what we do: read and write events on the calendars
/// (`calendar.events`), list the calendars to choose one (`calendar.calendarlist.readonly`) and
/// read the account e-mail (`openid`, `email`). The old connector asked for `calendar.readonly`.
pub const GOOGLE_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/calendar.events",
    "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    "openid",
    "email",
];

/// The scopes of the old Google Calendar integration.
pub const GOOGLE_LEGACY_SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/calendar",
    "https://www.googleapis.com/auth/calendar.events",
];

/// The scopes of the old Outlook Calendar connector.
pub const OUTLOOK_SCOPES: &[&str] = &["Calendars.ReadWrite", "offline_access", "User.Read"];

/// The scopes of the old Outlook email connector.
pub const OUTLOOK_EMAIL_SCOPES: &[&str] = &["offline_access", "User.Read", "Mail.Read"];

/// The saved settings of one calendar connection (`calendar_integrations.sync_settings`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SyncSettings {
    /// One of `DIRECTIONS`.
    pub sync_direction: String,
    pub lookback_days: i64,
    pub lookahead_days: i64,
    /// Minutes between automatic syncs (15..1440).
    pub sync_interval: i64,
    pub auto_sync: bool,
    pub default_project_id: Option<i64>,
    pub calendar_id: Option<String>,
    pub calendar_name: Option<String>,
    pub server_url: Option<String>,
    pub calendar_url: Option<String>,
    pub verify_ssl: bool,
    /// SHA-256 (64 lowercase hex) of the server certificate that an administrator approved for
    /// this connection's server address. `None`: the certificate is checked the normal way.
    pub trusted_cert_fingerprint: Option<String>,
    /// `host:port` the approved certificate belongs to. A pin is never used for another address.
    pub trusted_cert_address: Option<String>,
    pub feed_url: Option<String>,
    pub file_name: Option<String>,
    pub file_path: Option<String>,
    pub username: Option<String>,
    pub email: Option<String>,
}

impl SyncSettings {
    pub fn default_for(provider: Provider) -> SyncSettings {
        SyncSettings {
            sync_direction: match provider {
                Provider::Caldav | Provider::IcsFile | Provider::IcsFeed => {
                    Direction::Import.as_str().to_owned()
                }
                Provider::Google | Provider::Outlook => Direction::Both.as_str().to_owned(),
            },
            lookback_days: LOOKBACK_DEFAULT,
            lookahead_days: LOOKAHEAD_DEFAULT,
            sync_interval: SYNC_INTERVAL_DEFAULT,
            auto_sync: matches!(provider, Provider::Google | Provider::Outlook),
            default_project_id: None,
            calendar_id: match provider {
                Provider::Google => Some("primary".to_owned()),
                Provider::Outlook => Some("calendar".to_owned()),
                _ => None,
            },
            calendar_name: None,
            server_url: None,
            calendar_url: None,
            verify_ssl: true,
            trusted_cert_fingerprint: None,
            trusted_cert_address: None,
            feed_url: None,
            file_name: None,
            file_path: None,
            username: None,
            email: None,
        }
    }

    pub fn direction(&self) -> Direction {
        Direction::parse(&self.sync_direction).unwrap_or(Direction::Import)
    }

    /// Reads the stored JSON, also older key names (`sync_days_back`, `import`/`export`/`both`).
    pub fn from_stored(provider: Provider, text: &str) -> SyncSettings {
        let raw: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let mut out = SyncSettings::default_for(provider);
        let s = |key: &str| -> Option<String> {
            raw.get(key)
                .and_then(Value::as_str)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let i = |key: &str| raw.get(key).and_then(Value::as_i64);
        let b = |key: &str| raw.get(key).and_then(Value::as_bool);
        if let Some(v) = s("sync_direction").and_then(|v| Direction::parse(&v)) {
            out.sync_direction = v.as_str().to_owned();
        }
        if let Some(v) = i("lookback_days").or_else(|| i("sync_days_back")) {
            out.lookback_days = v.clamp(LOOKBACK_MIN, LOOKBACK_MAX);
        }
        if let Some(v) = i("lookahead_days") {
            out.lookahead_days = v.clamp(1, LOOKBACK_MAX);
        }
        if let Some(v) = i("sync_interval") {
            out.sync_interval = v.clamp(SYNC_INTERVAL_MIN, SYNC_INTERVAL_MAX);
        }
        if let Some(v) = b("auto_sync") {
            out.auto_sync = v;
        }
        if let Some(v) = raw.get("default_project_id").and_then(Value::as_i64) {
            out.default_project_id = Some(v);
        }
        for (key, slot) in [
            ("calendar_id", &mut out.calendar_id),
            ("calendar_name", &mut out.calendar_name),
            ("server_url", &mut out.server_url),
            ("calendar_url", &mut out.calendar_url),
            ("feed_url", &mut out.feed_url),
            ("file_name", &mut out.file_name),
            ("file_path", &mut out.file_path),
            ("username", &mut out.username),
            ("email", &mut out.email),
        ] {
            if let Some(v) = s(key) {
                *slot = Some(v);
            }
        }
        if let Some(v) = b("verify_ssl") {
            out.verify_ssl = v;
        }
        if let Some(v) =
            s("trusted_cert_fingerprint").and_then(|v| twb_core::http::normalize_fingerprint(&v))
        {
            out.trusted_cert_fingerprint = Some(v);
        }
        if let Some(v) = s("trusted_cert_address") {
            out.trusted_cert_address = Some(v.to_ascii_lowercase());
        }
        out
    }

    pub fn to_json(&self) -> Value {
        json!({
            "sync_direction": self.sync_direction,
            "lookback_days": self.lookback_days,
            "lookahead_days": self.lookahead_days,
            "sync_interval": self.sync_interval,
            "auto_sync": self.auto_sync,
            "default_project_id": self.default_project_id,
            "calendar_id": self.calendar_id,
            "calendar_name": self.calendar_name,
            "server_url": self.server_url,
            "calendar_url": self.calendar_url,
            "verify_ssl": self.verify_ssl,
            "trusted_cert_fingerprint": self.trusted_cert_fingerprint,
            "trusted_cert_address": self.trusted_cert_address,
            "feed_url": self.feed_url,
            "file_name": self.file_name,
            "file_path": self.file_path,
            "username": self.username,
            "email": self.email,
        })
    }

    pub fn to_text(&self) -> String {
        self.to_json().to_string()
    }
}

fn truthy(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_i64().unwrap_or(0) != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Some(true),
            "false" | "0" | "off" | "no" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// A field of the form that may be absent. `null` or `""` removes an optional text.
fn text_of(input: &Value, key: &str) -> Option<Option<String>> {
    let value = input.get(key)?;
    if value.is_null() {
        return Some(None);
    }
    let text = value.as_str().unwrap_or_default().trim().to_owned();
    Some(if text.is_empty() { None } else { Some(text) })
}

/// The settings after a change from the API, with the checks of the old CalDAV setup page.
/// `input` is the JSON body; a missing key keeps the old value.
pub fn apply_settings(
    provider: Provider,
    old: &SyncSettings,
    input: &Value,
    allow_private: bool,
) -> Result<SyncSettings> {
    let defaults = SyncSettings::default_for(provider);
    let mut next = old.clone();

    if let Some(value) = input.get("sync_direction").filter(|v| !v.is_null()) {
        let text = value.as_str().unwrap_or_default();
        next.sync_direction = Direction::parse(text)
            .unwrap_or_else(|| {
                Direction::parse(&defaults.sync_direction).unwrap_or(Direction::Import)
            })
            .as_str()
            .to_owned();
    }
    let lookback_value = input
        .get("lookback_days")
        .or_else(|| input.get("sync_days_back"))
        .filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()));
    if let Some(value) = lookback_value {
        let days = match value {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        };
        let days = days.ok_or_else(|| {
            Error::field("lookback_days", "Lookback days must be a valid number.")
        })?;
        if !(LOOKBACK_MIN..=LOOKBACK_MAX).contains(&days) {
            return Err(Error::field(
                "lookback_days",
                "Lookback days must be between 1 and 365.",
            ));
        }
        next.lookback_days = days;
    }
    if let Some(value) = input
        .get("lookahead_days")
        .filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()))
    {
        let days = match value {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        };
        let days = days.ok_or_else(|| {
            Error::field("lookahead_days", "Lookahead days must be a valid number.")
        })?;
        if !(1..=LOOKBACK_MAX).contains(&days) {
            return Err(Error::field(
                "lookahead_days",
                "Lookahead days must be between 1 and 365.",
            ));
        }
        next.lookahead_days = days;
    }
    if let Some(value) = input.get("sync_interval").filter(|v| !v.is_null()) {
        // As the old page: a value that is not a number falls back to 60.
        let minutes = match value {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        }
        .unwrap_or(SYNC_INTERVAL_DEFAULT);
        next.sync_interval = minutes.clamp(SYNC_INTERVAL_MIN, SYNC_INTERVAL_MAX);
    }
    if let Some(value) = input.get("auto_sync").filter(|v| !v.is_null())
        && let Some(on) = truthy(value)
    {
        next.auto_sync = on;
    }
    if let Some(value) = input.get("verify_ssl").filter(|v| !v.is_null())
        && let Some(on) = truthy(value)
    {
        next.verify_ssl = on;
    }
    if input.get("default_project_id").is_some() {
        match input.get("default_project_id") {
            Some(Value::Null) => next.default_project_id = None,
            Some(Value::Number(n)) => next.default_project_id = n.as_i64(),
            Some(Value::String(s)) if s.trim().is_empty() => next.default_project_id = None,
            Some(Value::String(s)) => {
                next.default_project_id = Some(s.trim().parse::<i64>().map_err(|_| {
                    Error::field("default_project_id", "Invalid project selected.")
                })?);
            }
            _ => next.default_project_id = None,
        }
    }
    for key in [
        "calendar_id",
        "calendar_name",
        "server_url",
        "calendar_url",
        "feed_url",
        "username",
        "email",
    ] {
        if let Some(value) = text_of(input, key) {
            match key {
                "calendar_id" => next.calendar_id = value,
                "calendar_name" => next.calendar_name = value,
                "server_url" => next.server_url = value,
                "calendar_url" => next.calendar_url = value,
                "feed_url" => next.feed_url = value,
                "username" => next.username = value,
                "email" => next.email = value,
                _ => {}
            }
        }
    }
    if matches!(provider, Provider::Google | Provider::Outlook) && next.calendar_id.is_none() {
        next.calendar_id = defaults.calendar_id.clone();
    }
    if next.calendar_id.as_deref() == Some("") {
        next.calendar_id = defaults.calendar_id.clone();
    }
    if next.caldav_address() != old.caldav_address() {
        next.trusted_cert_fingerprint = None;
        next.trusted_cert_address = None;
    }
    check_urls(&next, provider, allow_private)?;
    Ok(next)
}

/// The `host:port` of the CalDAV server address of these settings, lowercase.
pub fn address_key(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    Some(format!("{host}:{port}"))
}

impl SyncSettings {
    /// The `host:port` a CalDAV certificate approval belongs to.
    pub fn caldav_address(&self) -> Option<String> {
        self.server_url
            .as_deref()
            .or(self.calendar_url.as_deref())
            .and_then(address_key)
    }
}

/// Checks a server, calendar or feed address the way the old setup page did.
pub fn check_urls(settings: &SyncSettings, provider: Provider, allow_private: bool) -> Result<()> {
    for (key, value, label) in [
        ("server_url", &settings.server_url, "Server URL"),
        ("calendar_url", &settings.calendar_url, "Calendar URL"),
        ("feed_url", &settings.feed_url, "Feed URL"),
    ] {
        if let Some(url) = value {
            twb_core::http::check_url(url, allow_private).map_err(|_| {
                Error::field(
                    key,
                    format!(
                        "{label} must be a valid http(s) URL and must not target blocked hosts."
                    ),
                )
            })?;
        }
    }
    if provider == Provider::Caldav
        && settings.server_url.is_none()
        && settings.calendar_url.is_none()
    {
        return Err(Error::field(
            "server_url",
            "Either server URL or calendar URL is required.",
        ));
    }
    if provider == Provider::IcsFeed && settings.feed_url.is_none() {
        return Err(Error::field("feed_url", "Feed URL is required."));
    }
    Ok(())
}

// ---- time helpers shared by providers ----

/// CalDAV time-range and iCalendar UTC stamp: `YYYYMMDDTHHMMSSZ`.
pub fn caldav_utc(instant: Instant) -> String {
    instant.chrono().format("%Y%m%dT%H%M%SZ").to_string()
}

/// Google / Graph RFC 3339 stamp in UTC.
pub fn iso_utc(instant: Instant) -> String {
    instant.chrono().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Graph dateTime in UTC without the `Z`, as the old Outlook connector sent it.
pub fn iso_utc_no_z(instant: Instant) -> String {
    instant.chrono().format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// A CalDAV basic date `YYYYMMDD`.
pub fn ical_date(date: Date) -> String {
    date.format("%Y%m%d")
}

/// The time zone for a name from Google (IANA) or Microsoft Graph (Windows names such as
/// "Pacific Standard Time"), mapped through the CLDR table.
pub fn resolved_zone(name: Option<&str>) -> Option<twb_core::Tz> {
    let name = name?.trim();
    if name.is_empty() {
        return None;
    }
    let iana = crate::windows_zones::iana(name)?;
    twb_core::time::zone(&iana).ok()
}

/// Reads `YYYYMMDDTHHMMSSZ`, `YYYYMMDDTHHMMSS` (with a zone or UTC) or RFC 3339
/// (`2026-03-04T09:30:00Z`, with or without an offset, fractions and a zone name).
pub fn parse_instant(text: &str, zone_name: Option<&str>) -> Option<Instant> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains('-') && text.contains(':') {
        let head = text.get(0..19)?;
        let tail = text.get(19..).unwrap_or("");
        let has_offset =
            text.ends_with('Z') || text.ends_with('z') || tail.contains('+') || tail.contains('-');
        if has_offset {
            return Instant::parse(text).ok();
        }
        // No offset: the date and time are in the given zone, else UTC.
        let date = Date::parse(head.get(0..10)?).ok()?;
        let time = chrono::NaiveTime::parse_from_str(head.get(11..19)?, "%H:%M:%S").ok()?;
        let zone = resolved_zone(zone_name).or_else(|| twb_core::time::zone("UTC").ok())?;
        return Instant::from_local(date, time, zone).ok();
    }
    let bytes = text.as_bytes();
    if bytes.len() < 15 || !text.contains('T') {
        return None;
    }
    let date = Date::parse(&format!("{}-{}-{}", &text[0..4], &text[4..6], &text[6..8])).ok()?;
    let hh: u32 = text[9..11].parse().ok()?;
    let mm: u32 = text[11..13].parse().ok()?;
    let ss: u32 = text[13..15].parse().ok()?;
    let time = chrono::NaiveTime::from_hms_opt(hh, mm, ss)?;
    let utc_zone = || twb_core::time::zone("UTC").ok();
    let utc = text.ends_with('Z');
    if utc {
        return Instant::from_local(date, time, utc_zone()?).ok();
    }
    if let Some(zone) = resolved_zone(zone_name) {
        return Instant::from_local(date, time, zone).ok();
    }
    // A floating time is taken as UTC, as the old CalDAV connector did.
    Instant::from_local(date, time, utc_zone()?).ok()
}

/// Reads `P1D`, `PT1H30M`, `P1W` and the like into seconds.
pub fn parse_duration(text: &str) -> Option<i64> {
    let text = text.trim().to_ascii_uppercase();
    let rest = text.strip_prefix('P')?;
    let mut total = 0i64;
    let mut number = String::new();
    let mut in_time = false;
    for ch in rest.chars() {
        if ch == 'T' {
            in_time = true;
            continue;
        }
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        let n: i64 = number.parse().ok()?;
        number.clear();
        total += match ch {
            'W' => n * 7 * 86400,
            'D' => n * 86400,
            'H' if in_time => n * 3600,
            'M' if in_time => n * 60,
            'S' if in_time => n,
            _ => return None,
        };
    }
    if !number.is_empty() {
        return None;
    }
    Some(total)
}

pub fn check_direction_fields() -> Value {
    json!({ "sync_direction": DIRECTIONS })
}
