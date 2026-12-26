//! The rules of a repeating task template: the next run date, the name of the task it makes,
//! and the lists the old program accepted.

use chrono::{Datelike, Months};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "Frequency")]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    pub fn as_str(self) -> &'static str {
        match self {
            Frequency::Daily => "daily",
            Frequency::Weekly => "weekly",
            Frequency::Monthly => "monthly",
            Frequency::Yearly => "yearly",
        }
    }

    pub fn parse(text: &str) -> Result<Frequency> {
        match text.trim().to_ascii_lowercase().as_str() {
            "daily" => Ok(Frequency::Daily),
            "weekly" => Ok(Frequency::Weekly),
            "monthly" => Ok(Frequency::Monthly),
            "yearly" => Ok(Frequency::Yearly),
            _ => Err(Error::field(
                "frequency",
                "Choose daily, weekly, monthly or yearly.",
            )),
        }
    }
}

impl ToSql for Frequency {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for Frequency {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        Frequency::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

pub const PRIORITIES: [&str; 4] = ["low", "medium", "high", "urgent"];

pub fn priority(text: &str) -> Result<String> {
    let value = text.trim().to_ascii_lowercase();
    if PRIORITIES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(Error::field(
            "priority",
            "Choose low, medium, high or urgent.",
        ))
    }
}

fn add_months(from: Date, months: i64) -> Result<Date> {
    let count = u32::try_from(months)
        .map_err(|_| Error::field("interval", "The interval is too large."))?;
    from.chrono()
        .checked_add_months(Months::new(count))
        .map(Date::from_chrono)
        .ok_or_else(|| Error::field("next_run_date", "The next date is too far in the future."))
}

/// `RecurringTask.calculate_next_run_date`: the next date after a run, by frequency and interval.
pub fn next_run(from: Date, frequency: Frequency, interval: i64) -> Result<Date> {
    if interval < 1 {
        return Err(Error::field("interval", "The interval must be 1 or more."));
    }
    match frequency {
        Frequency::Daily => Ok(from.add_days(interval)),
        Frequency::Weekly => Ok(from.add_days(interval * 7)),
        Frequency::Monthly => add_months(from, interval),
        Frequency::Yearly => add_months(from, interval * 12),
    }
}

/// The name of a task made from the template: `{{date}}`, `{{week}}` and `{{month}}`.
pub fn task_name(template: &str, run_date: Date) -> String {
    template
        .replace("{{date}}", &run_date.format("%Y-%m-%d"))
        .replace(
            "{{week}}",
            &format!("Week {}", run_date.chrono().iso_week().week()),
        )
        .replace("{{month}}", &run_date.format("%B"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_date_follows_the_frequency_and_the_interval() {
        let d = |s| Date::parse(s).unwrap();
        assert_eq!(
            next_run(d("2026-03-04"), Frequency::Daily, 1).unwrap(),
            d("2026-03-05")
        );
        assert_eq!(
            next_run(d("2026-03-04"), Frequency::Daily, 3).unwrap(),
            d("2026-03-07")
        );
        assert_eq!(
            next_run(d("2026-03-04"), Frequency::Weekly, 2).unwrap(),
            d("2026-03-18")
        );
        assert_eq!(
            next_run(d("2026-01-31"), Frequency::Monthly, 1).unwrap(),
            d("2026-02-28")
        );
        assert_eq!(
            next_run(d("2024-02-29"), Frequency::Yearly, 1).unwrap(),
            d("2025-02-28")
        );
        assert!(next_run(d("2026-03-04"), Frequency::Daily, 0).is_err());
    }

    #[test]
    fn the_name_fills_in_the_date_week_and_month() {
        let date = Date::parse("2026-03-04").unwrap();
        assert_eq!(task_name("Report {{date}}", date), "Report 2026-03-04");
        assert_eq!(task_name("{{week}} check", date), "Week 10 check");
        assert_eq!(task_name("{{month}} close", date), "March close");
    }
}
