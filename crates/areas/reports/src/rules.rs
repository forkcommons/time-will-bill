//! The rules of the reports: date ranges, hours and money rounding, the buckets of money owed,
//! and the rules of a public share link.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::{Date, Dec4, Error, Instant, Result, auth};

/// The old default period of a report: the last 30 days, today included at the end.
pub const DEFAULT_DAYS: i64 = 30;

/// A date argument: `YYYY-MM-DD`, or the default when it is empty.
pub fn date_arg(value: Option<&str>, field: &str, default: Date) -> Result<Date> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(default),
        Some(text) => {
            Date::parse(text).map_err(|_| Error::field(field, "Enter a date like 2026-03-04."))
        }
    }
}

/// `start_date` and `end_date` of a report. Without them: the last 30 days.
pub fn date_range(start: Option<&str>, end: Option<&str>, today: Date) -> Result<(Date, Date)> {
    let default_start = today.add_days(-DEFAULT_DAYS);
    let start_day = date_arg(start, "start_date", default_start)?;
    let end_day = date_arg(end, "end_date", today)?;
    if start_day > end_day {
        return Err(Error::field(
            "end_date",
            "The end date must be on or after the start date.",
        ));
    }
    Ok((start_day, end_day))
}

/// The old `_report_days_from_request`: 1 to 365, default 30.
pub fn report_days(text: Option<&str>) -> i64 {
    text.and_then(|t| t.trim().parse::<i64>().ok())
        .unwrap_or(DEFAULT_DAYS)
        .clamp(1, 365)
}

/// A `days` argument of an analytics door: a whole number, default 30. A wrong value is an error.
pub fn days_arg(text: Option<&str>, default: i64) -> Result<i64> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(default),
        Some(t) => t
            .parse::<i64>()
            .map_err(|_| Error::field("days", "Enter a whole number of days.")),
    }
}

/// Hours with two decimals, half up.
pub fn hours(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(2)
}

/// Hours with one decimal, half up.
pub fn hours_1(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds.max(0))?.round_to(1)
}

/// A share in percent, with `decimals` places.
pub fn percent(part: Dec4, whole: Dec4, decimals: u32) -> Result<Dec4> {
    if whole <= Dec4::ZERO {
        return Ok(Dec4::ZERO);
    }
    part.percent_of(whole, decimals)
}

/// The change from `before` to `after` in percent, with one decimal.
pub fn change_percent(after: Dec4, before: Dec4) -> Result<Dec4> {
    if before <= Dec4::ZERO {
        return Ok(Dec4::ZERO);
    }
    let diff = after.sub(before)?;
    diff.percent_of(before, 1)
}

/// The change in percent, or `None` when there was nothing before (the old week comparison).
pub fn change_percent_or_none(after: Dec4, before: Dec4) -> Result<Option<Dec4>> {
    if before <= Dec4::ZERO {
        return Ok(None);
    }
    Ok(Some(change_percent(after, before)?))
}

/// Sum of whole seconds of hours per day.
pub fn add_seconds(a: i64, b: i64) -> i64 {
    a.saturating_add(b)
}

/// How old a debt is, counted from the due date to the day of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AgingBucket {
    NotDue,
    Days1To30,
    Days31To60,
    Days61To90,
    Over90,
}

/// The bucket of an open bill on `as_of`. Negative days are not due yet.
pub fn aging_bucket(age_days: i64) -> AgingBucket {
    match age_days {
        i64::MIN..=0 => AgingBucket::NotDue,
        1..=30 => AgingBucket::Days1To30,
        31..=60 => AgingBucket::Days31To60,
        61..=90 => AgingBucket::Days61To90,
        _ => AgingBucket::Over90,
    }
}

/// Days from the due date to the day of the report.
pub fn age_days(due: Date, as_of: Date) -> i64 {
    as_of.days_since(due)
}

/// A public share link as the old `SharedReportLink`.
#[derive(Debug, Clone)]
pub struct SharedLink {
    pub id: i64,
    pub token: String,
    pub saved_view_id: i64,
    pub report_name: Option<String>,
    pub report_config_snapshot: String,
    pub created_by_id: i64,
    pub expires_at: Option<Instant>,
    pub password_hash: Option<String>,
    pub view_count: i64,
    pub last_accessed_at: Option<Instant>,
    pub is_active: bool,
    pub created_at: Instant,
}

impl SharedLink {
    pub fn requires_password(&self) -> bool {
        self.password_hash.as_deref().is_some_and(|h| !h.is_empty())
    }

    /// A link without a password takes any password; a link with one needs the right one.
    pub fn check_password(&self, password: Option<&str>) -> bool {
        if !self.requires_password() {
            return true;
        }
        match password {
            Some(text) if !text.is_empty() => {
                auth::verify_password(text, self.password_hash.as_deref())
            }
            _ => false,
        }
    }

    pub fn is_expired(&self, now: Instant) -> bool {
        self.expires_at.is_some_and(|at| now >= at)
    }

    pub fn is_accessible(&self, now: Instant) -> bool {
        self.is_active && !self.is_expired(now)
    }

    /// The saved configuration. A broken text gives an empty object.
    pub fn get_config(&self) -> serde_json::Value {
        serde_json::from_str(&self.report_config_snapshot).unwrap_or_else(|_| serde_json::json!({}))
    }

    pub fn record_access(&mut self, now: Instant) {
        self.view_count += 1;
        self.last_accessed_at = Some(now);
    }
}

/// Hash a password for a share link. An empty password removes it.
pub fn password_hash(password: Option<&str>) -> Result<Option<String>> {
    match password.map(str::trim).filter(|p| !p.is_empty()) {
        None => Ok(None),
        Some(text) => Ok(Some(auth::hash_password(text)?)),
    }
}

/// The old expiry choices of a share link, in days.
pub fn expiry_days(choice: Option<&str>) -> Result<Option<i64>> {
    match choice
        .unwrap_or("never")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "7d" => Ok(Some(7)),
        "30d" => Ok(Some(30)),
        "never" | "" => Ok(None),
        _ => Err(Error::field("expiry", "Choose 7d, 30d or never.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::Dec4;

    fn day(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn aging_buckets_follow_the_due_date() {
        assert_eq!(aging_bucket(-3), AgingBucket::NotDue);
        assert_eq!(aging_bucket(0), AgingBucket::NotDue);
        assert_eq!(aging_bucket(1), AgingBucket::Days1To30);
        assert_eq!(aging_bucket(30), AgingBucket::Days1To30);
        assert_eq!(aging_bucket(31), AgingBucket::Days31To60);
        assert_eq!(aging_bucket(60), AgingBucket::Days31To60);
        assert_eq!(aging_bucket(61), AgingBucket::Days61To90);
        assert_eq!(aging_bucket(90), AgingBucket::Days61To90);
        assert_eq!(aging_bucket(91), AgingBucket::Over90);
        assert_eq!(age_days(day("2026-01-31"), day("2026-03-04")), 32);
        assert_eq!(age_days(day("2026-03-10"), day("2026-03-04")), -6);
    }

    #[test]
    fn dates_and_days_are_checked() {
        let today = day("2026-03-04");
        assert_eq!(
            date_range(None, None, today).unwrap(),
            (day("2026-02-02"), today)
        );
        assert_eq!(
            date_range(Some("2026-01-01"), Some("2026-01-31"), today).unwrap(),
            (day("2026-01-01"), day("2026-01-31"))
        );
        let bad = date_range(Some("2026-02-30"), None, today).unwrap_err();
        assert_eq!(bad.status.as_u16(), 400);
        let back = date_range(Some("2026-03-05"), Some("2026-03-04"), today).unwrap_err();
        assert!(back.fields.contains_key("end_date"));
        assert_eq!(report_days(None), 30);
        assert_eq!(report_days(Some("0")), 1);
        assert_eq!(report_days(Some("999")), 365);
        assert_eq!(report_days(Some("x")), 30);
        assert_eq!(days_arg(Some("7"), 30).unwrap(), 7);
        assert!(days_arg(Some("x"), 30).is_err());
    }

    #[test]
    fn money_rounding_matches_the_old_rules() {
        assert_eq!(hours(3600).unwrap(), Dec4::from_int(1).unwrap());
        assert_eq!(hours(5400).unwrap(), Dec4::parse("1.5").unwrap());
        assert_eq!(hours(1000).unwrap(), Dec4::parse("0.28").unwrap());
        assert_eq!(
            percent(Dec4::parse("1").unwrap(), Dec4::parse("4").unwrap(), 1).unwrap(),
            Dec4::parse("25").unwrap()
        );
        assert_eq!(
            change_percent(Dec4::parse("120").unwrap(), Dec4::parse("100").unwrap()).unwrap(),
            Dec4::parse("20").unwrap()
        );
        assert_eq!(
            change_percent_or_none(Dec4::parse("5").unwrap(), Dec4::ZERO).unwrap(),
            None
        );
    }

    #[test]
    fn a_share_link_password_expiry_and_config_follow_the_old_model() {
        let now = Instant::parse("2026-03-04T10:00:00Z").unwrap();
        let mut link = SharedLink {
            id: 1,
            token: "abc".into(),
            saved_view_id: 2,
            report_name: Some("Monthly".into()),
            report_config_snapshot: r#"{"report":"time"}"#.into(),
            created_by_id: 1,
            expires_at: Some(now.add_seconds(60)),
            password_hash: password_hash(Some("open-sesame")).unwrap(),
            view_count: 0,
            last_accessed_at: None,
            is_active: true,
            created_at: now,
        };
        assert!(link.requires_password());
        assert!(link.check_password(Some("open-sesame")));
        assert!(!link.check_password(Some("wrong")));
        assert!(!link.check_password(None));
        assert!(link.is_accessible(now));
        assert!(link.is_expired(now.add_seconds(60)));
        assert!(!link.is_accessible(now.add_seconds(60)));
        link.record_access(now);
        assert_eq!(link.view_count, 1);
        assert_eq!(link.last_accessed_at, Some(now));
        assert_eq!(link.get_config(), serde_json::json!({"report": "time"}));
        link.password_hash = None;
        assert!(!link.requires_password());
        assert!(link.check_password(None));
        link.is_active = false;
        assert!(!link.is_accessible(now));
        assert_eq!(expiry_days(Some("7d")).unwrap(), Some(7));
        assert_eq!(expiry_days(Some("30d")).unwrap(), Some(30));
        assert_eq!(expiry_days(None).unwrap(), None);
        assert!(expiry_days(Some("1y")).is_err());
        let broken = SharedLink {
            report_config_snapshot: "not json".into(),
            ..link
        };
        assert_eq!(broken.get_config(), serde_json::json!({}));
    }
}
