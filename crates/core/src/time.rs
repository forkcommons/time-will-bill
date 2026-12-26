//! `Instant` (UTC, whole seconds), `Date`, time zones and the clock that tests can set.

use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use chrono::{
    DateTime, Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, TimeZone, Utc,
};
pub use chrono_tz::Tz;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::de::{self, Deserialize, Deserializer};
use serde::{Serialize, Serializer};

use crate::error::{Error, Result};

/// A time zone by its name, such as "Europe/Rome".
pub fn zone(name: &str) -> Result<Tz> {
    name.trim()
        .parse()
        .map_err(|_| Error::invalid("This is not a known time zone."))
}

/// A moment. Stored and sent as `YYYY-MM-DDTHH:MM:SSZ`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(DateTime<Utc>);

impl Instant {
    pub fn now() -> Self {
        Self::from_unix(Utc::now().timestamp())
    }

    pub fn from_unix(seconds: i64) -> Self {
        Self(DateTime::from_timestamp(seconds, 0).unwrap_or(DateTime::UNIX_EPOCH))
    }

    pub fn unix(self) -> i64 {
        self.0.timestamp()
    }

    pub fn chrono(self) -> DateTime<Utc> {
        self.0
    }

    /// Reads RFC 3339, with `Z` or an offset. Parts of a second are dropped.
    pub fn parse(text: &str) -> Result<Self> {
        DateTime::parse_from_rfc3339(text.trim())
            .map(|t| Self::from_unix(t.timestamp()))
            .map_err(|_| Error::invalid("Enter a date and time, like 2026-03-04T09:30:00Z."))
    }

    pub fn add_seconds(self, seconds: i64) -> Self {
        Self::from_unix(self.unix().saturating_add(seconds))
    }

    pub fn seconds_since(self, earlier: Instant) -> i64 {
        self.unix() - earlier.unix()
    }

    /// The wall clock of this moment in a zone.
    pub fn local(self, tz: Tz) -> NaiveDateTime {
        self.0.with_timezone(&tz).naive_local()
    }

    pub fn date_in(self, tz: Tz) -> Date {
        Date(self.local(tz).date())
    }

    /// The moment of a wall clock time. A time that happens twice gives the first; a time that the clock
    /// skips gives the moment one hour later.
    pub fn from_local(date: Date, time: NaiveTime, tz: Tz) -> Result<Self> {
        let at = date.0.and_time(time);
        tz.from_local_datetime(&at)
            .earliest()
            .or_else(|| {
                tz.from_local_datetime(&(at + chrono::Duration::hours(1)))
                    .earliest()
            })
            .map(|t| Self::from_unix(t.timestamp()))
            .ok_or_else(|| Error::invalid("This time does not exist."))
    }
}

/// A calendar day. Stored and sent as `YYYY-MM-DD`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(NaiveDate);

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Result<Self> {
        NaiveDate::from_ymd_opt(year, month, day)
            .map(Self)
            .ok_or_else(|| Error::invalid("This date does not exist."))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let bad = || Error::invalid("Enter a date, like 2026-03-04.");
        if text.len() != 10 {
            return Err(bad());
        }
        NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .map(Self)
            .map_err(|_| bad())
    }

    pub fn from_chrono(d: NaiveDate) -> Self {
        Self(d)
    }

    pub fn chrono(self) -> NaiveDate {
        self.0
    }

    pub fn add_days(self, days: i64) -> Self {
        let d = if days >= 0 {
            self.0.checked_add_days(Days::new(days as u64))
        } else {
            self.0.checked_sub_days(Days::new(days.unsigned_abs()))
        };
        Self(d.unwrap_or(self.0))
    }

    pub fn days_since(self, earlier: Date) -> i64 {
        (self.0 - earlier.0).num_days()
    }

    /// 0 = Monday ... 6 = Sunday.
    pub fn weekday_from_monday(self) -> u32 {
        self.0.weekday().num_days_from_monday()
    }

    pub fn is_weekend(self) -> bool {
        self.weekday_from_monday() >= 5
    }

    /// The first day of the week that holds this day. `week_start_day` is as the person setting:
    /// 0 = Sunday, 1 = Monday.
    pub fn week_start(self, week_start_day: i64) -> Self {
        let today = self.0.weekday().num_days_from_sunday() as i64;
        self.add_days(-(today - week_start_day).rem_euclid(7))
    }

    pub fn year(self) -> i32 {
        self.0.year()
    }

    pub fn month(self) -> u32 {
        self.0.month()
    }

    pub fn day(self) -> u32 {
        self.0.day()
    }

    /// With a chrono pattern, such as "%b %d, %Y".
    pub fn format(self, pattern: &str) -> String {
        self.0.format(pattern).to_string()
    }
}

macro_rules! text_type {
    ($name:ident, $write:expr) => {
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let write: fn(&$name) -> String = $write;
                f.pad(&write(self))
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{self}")
            }
        }
        impl FromStr for $name {
            type Err = Error;
            fn from_str(s: &str) -> Result<Self> {
                Self::parse(s)
            }
        }
        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                Self::parse(&s).map_err(|e| de::Error::custom(e.message))
            }
        }
        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(self.to_string().into())
            }
        }
        impl FromSql for $name {
            fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
                Self::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
            }
        }
        impl ts_rs::TS for $name {
            type WithoutGenerics = Self;
            type OptionInnerType = Self;
            fn name(_: &ts_rs::Config) -> String {
                "string".to_owned()
            }
            fn inline(c: &ts_rs::Config) -> String {
                Self::name(c)
            }
        }
    };
}

text_type!(Instant, |t| t.0.to_rfc3339_opts(SecondsFormat::Secs, true));
text_type!(Date, |d| d.0.format("%Y-%m-%d").to_string());

/// The moment `TWB_TEST_NOW` names (RFC 3339), when the program is a debug build. A release build
/// ignores the variable: a test clock can never move the money day of a real office.
pub fn test_now_from_value(text: Option<&str>) -> Option<Instant> {
    #[cfg(debug_assertions)]
    {
        let text = text?.trim();
        (!text.is_empty())
            .then(|| Instant::parse(text).ok())
            .flatten()
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = text;
        None
    }
}

/// [`test_now_from_value`] with the value of `TWB_TEST_NOW`.
pub fn test_now_from_env() -> Option<Instant> {
    test_now_from_value(std::env::var("TWB_TEST_NOW").ok().as_deref())
}

/// The time of the program. Tests set it; the program leaves it at the real time.
#[derive(Clone, Default)]
pub struct Clock(Arc<Mutex<Option<Instant>>>);

impl Clock {
    pub fn now(&self) -> Instant {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unwrap_or_else(Instant::now)
    }

    pub fn set(&self, at: Instant) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instants_and_dates_keep_their_text() {
        let t = Instant::parse("2026-03-04T10:00:00+02:00").unwrap();
        assert_eq!(t.to_string(), "2026-03-04T08:00:00Z");
        assert_eq!(
            Date::parse("2026-02-28").unwrap().add_days(1).to_string(),
            "2026-03-01"
        );
        assert!(Date::parse("2026-2-28").is_err());
        assert!(Date::parse("2026-02-30").is_err());
        assert!(Instant::parse("2026-03-04").is_err());
    }

    #[test]
    fn the_test_clock_variable_works_only_in_a_debug_build() {
        let text = Some("2026-06-15T08:00:00Z");
        #[cfg(debug_assertions)]
        assert_eq!(
            test_now_from_value(text).map(|t| t.to_string()),
            Some("2026-06-15T08:00:00Z".to_owned())
        );
        #[cfg(not(debug_assertions))]
        assert!(test_now_from_value(text).is_none());
        assert!(test_now_from_value(None).is_none());
        assert!(test_now_from_value(Some("  ")).is_none());
    }

    #[test]
    fn a_week_starts_on_the_day_the_person_chose() {
        let wednesday = Date::parse("2026-03-04").unwrap();
        assert_eq!(wednesday.week_start(1).to_string(), "2026-03-02");
        assert_eq!(wednesday.week_start(0).to_string(), "2026-03-01");
        assert_eq!(wednesday.week_start(4).to_string(), "2026-02-26");
        assert_eq!(
            Date::parse("2026-03-02").unwrap().week_start(1).to_string(),
            "2026-03-02"
        );
    }

    #[test]
    fn summer_time_is_handled() {
        let rome = zone("Europe/Rome").unwrap();
        let at = |d: &str, h, m| {
            Instant::from_local(
                Date::parse(d).unwrap(),
                NaiveTime::from_hms_opt(h, m, 0).unwrap(),
                rome,
            )
            .unwrap()
            .to_string()
        };
        // 02:30 does not exist on 29 March 2026; 02:30 happens twice on 25 October 2026.
        assert_eq!(at("2026-03-29", 2, 30), "2026-03-29T01:30:00Z");
        assert_eq!(at("2026-10-25", 2, 30), "2026-10-25T00:30:00Z");
        assert_eq!(
            Instant::parse("2026-03-04T23:30:00Z")
                .unwrap()
                .date_in(rome)
                .to_string(),
            "2026-03-05"
        );
    }
}
