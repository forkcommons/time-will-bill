//! The rules of a project: its type, status, money limits and file details, as the old program.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Result};

/// active, inactive or archived (old ProjectStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ProjectStatus")]
pub enum Status {
    Active,
    Inactive,
    Archived,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Inactive => "inactive",
            Status::Archived => "archived",
        }
    }

    pub fn parse(text: &str) -> Result<Status> {
        match text.trim().to_ascii_lowercase().as_str() {
            "active" => Ok(Status::Active),
            "inactive" => Ok(Status::Inactive),
            "archived" => Ok(Status::Archived),
            _ => Err(Error::field(
                "status",
                "Choose active, inactive or archived.",
            )),
        }
    }
}

impl ToSql for Status {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for Status {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        Status::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// The three project types of the agreed plan (lines 22, 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "BillingType")]
pub enum BillingType {
    Hourly,
    Fixed,
    Nonbillable,
}

impl BillingType {
    pub fn as_str(self) -> &'static str {
        match self {
            BillingType::Hourly => "hourly",
            BillingType::Fixed => "fixed",
            BillingType::Nonbillable => "nonbillable",
        }
    }

    pub fn parse(text: &str) -> Result<BillingType> {
        match text.trim().to_ascii_lowercase().as_str() {
            "hourly" | "time_and_materials" => Ok(BillingType::Hourly),
            "fixed" | "fixed_fee" => Ok(BillingType::Fixed),
            "nonbillable" | "non_billable" | "non-billable" => Ok(BillingType::Nonbillable),
            _ => Err(Error::field(
                "billing_type",
                "Choose hourly, fixed or nonbillable.",
            )),
        }
    }

    pub fn from_flags(billable: bool, is_fixed_fee: bool) -> BillingType {
        if !billable {
            BillingType::Nonbillable
        } else if is_fixed_fee {
            BillingType::Fixed
        } else {
            BillingType::Hourly
        }
    }

    pub fn flags(self) -> (bool, bool) {
        match self {
            BillingType::Hourly => (true, false),
            BillingType::Fixed => (true, true),
            BillingType::Nonbillable => (false, false),
        }
    }
}

pub fn clean_text(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

pub fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Project name is required"));
    }
    if name.chars().count() > 200 {
        return Err(Error::field(
            "name",
            "A project name can be at most 200 characters.",
        ));
    }
    Ok(name.to_owned())
}

pub fn clean_code(code: Option<String>) -> Result<Option<String>> {
    let Some(code) = clean_text(code) else {
        return Ok(None);
    };
    let upper = code.to_uppercase();
    if upper.chars().count() > 20 {
        return Err(Error::field(
            "code",
            "A project code can be at most 20 characters.",
        ));
    }
    Ok(Some(upper))
}

pub fn clean_billing_ref(value: Option<String>) -> Result<Option<String>> {
    let Some(value) = clean_text(value) else {
        return Ok(None);
    };
    if value.chars().count() > 100 {
        return Err(Error::field(
            "billing_ref",
            "A billing reference can be at most 100 characters.",
        ));
    }
    Ok(Some(value))
}

pub fn clean_description(value: Option<String>) -> Option<String> {
    clean_text(value).map(|s| s.chars().take(2000).collect())
}

pub fn clean_color(value: Option<String>) -> Result<Option<String>> {
    let Some(text) = clean_text(value) else {
        return Ok(None);
    };
    let bytes = text.as_bytes();
    let valid =
        bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit());
    if valid {
        Ok(Some(text))
    } else {
        Err(Error::field("color", "Choose a color like #1B4D89."))
    }
}

/// Money on a project or a fee: from 0, rounded to 2 decimals.
pub fn money_non_negative(value: Dec4, field: &str, label: &str) -> Result<Dec4> {
    if value.is_negative() {
        return Err(Error::field(field, format!("{label} cannot be negative.")));
    }
    value.round_to(2)
}

pub fn threshold_percent(value: i64, default: i64) -> Result<i64> {
    if !(0..=100).contains(&value) {
        return Err(Error::field(
            "budget_threshold_percent",
            "Enter a budget threshold percent from 0 to 100.",
        ));
    }
    Ok(if value == 0 && default != 0 {
        default
    } else {
        value
    })
}

pub fn date_field(value: &str, field: &str, label: &str) -> Result<Date> {
    let text = value.trim();
    if text.is_empty() {
        return Err(Error::field(field, format!("{label} is required.")));
    }
    Date::parse(text).map_err(|_| Error::field(field, format!("Choose a valid {label}.")))
}

/// A fee name: not empty, at most 200 characters.
pub fn fee_name(name: &str) -> Result<String> {
    let value = name.trim();
    if value.is_empty() {
        return Err(Error::field("name", "A fee needs a name."));
    }
    if value.chars().count() > 200 {
        return Err(Error::field(
            "name",
            "A fee name can be at most 200 characters.",
        ));
    }
    Ok(value.to_owned())
}

pub const MAX_FEE_AMOUNT: &str = "9999999999.99";

/// A fee amount: 0 or more, at most 9 999 999 999.99, rounded to cents.
pub fn fee_amount(value: Dec4) -> Result<Dec4> {
    let max = Dec4::parse(MAX_FEE_AMOUNT)?;
    if value.is_negative() || value > max {
        return Err(Error::field(
            "amount",
            "A fee needs an amount of zero or more.",
        ));
    }
    value.round_to(2)
}

pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 30,
    }
}

/// One date a month, on the same day; the last day of a shorter month.
pub fn month_date(start: Date, offset: i64, anchor_day: u32) -> Result<Date> {
    let index = start.month() as i64 - 1 + offset;
    let year = start.year() + (index.div_euclid(12)) as i32;
    let month = (index.rem_euclid(12) + 1) as u32;
    let day = anchor_day.min(days_in_month(year, month));
    Date::new(year, month, day)
}

/// The next run date of a recurring cost, from its scheduled date (old calculate_next_run_date).
pub fn next_run_date(frequency: &str, interval: i64, from: Date, anchor: Date) -> Result<Date> {
    let interval = interval.max(1);
    match frequency {
        "daily" => Ok(from.add_days(interval)),
        "weekly" => Ok(from.add_days(interval * 7)),
        "monthly" => {
            let index = from.month() as i64 - 1 + interval;
            let year = from.year() + (index.div_euclid(12)) as i32;
            let month = (index.rem_euclid(12) + 1) as u32;
            let day = anchor.day().min(days_in_month(year, month));
            Date::new(year, month, day)
        }
        "yearly" => {
            let year = from.year() + interval as i32;
            let month = anchor.month();
            let day = anchor.day().min(days_in_month(year, month));
            Date::new(year, month, day)
        }
        _ => Err(Error::field(
            "frequency",
            "Choose daily, weekly, monthly or yearly.",
        )),
    }
}

pub fn frequency_ok(text: &str) -> bool {
    matches!(text, "daily" | "weekly" | "monthly" | "yearly")
}

pub fn extension_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, ext)) => format!(".{}", ext.to_ascii_lowercase()),
        None => String::new(),
    }
}

pub fn is_image(name: &str) -> bool {
    matches!(
        extension_of(name).as_str(),
        ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".svg"
    )
}

pub fn is_pdf(name: &str) -> bool {
    extension_of(name) == ".pdf"
}

pub fn is_document(name: &str) -> bool {
    matches!(
        extension_of(name).as_str(),
        ".doc" | ".docx" | ".txt" | ".rtf"
    )
}

pub fn file_size_display(size: i64) -> Result<String> {
    if size < 1024 {
        return Ok(format!("{size} B"));
    }
    let n = Dec4::from_int(size)?;
    if size < 1024 * 1024 {
        let kb = n.div_to(Dec4::from_int(1024)?, 2)?;
        return Ok(format!("{kb} KB"));
    }
    let mb = n.div_to(Dec4::from_int(1024 * 1024)?, 2)?;
    Ok(format!("{mb} MB"))
}

/// The old attachment type rules: the kind of file by its ending.
pub fn clean_attachment_kind(mime: Option<String>) -> String {
    clean_text(mime).unwrap_or_else(|| "application/octet-stream".to_owned())
}

/// The file endings a project attachment may have (old upload route).
pub const ATTACHMENT_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "pdf", "doc", "docx", "txt", "xls", "xlsx", "zip", "rar",
];

pub fn text_has(text: &str, patterns: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    patterns.iter().any(|p| lower.contains(p))
}

/// Old `_fee_day`: a date text for a fee form.
pub fn fee_day(value: Option<String>, missing: &str) -> Result<Date> {
    let Some(text) = value.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(Error::field("fee_date", missing));
    };
    Date::parse(text).map_err(|_| Error::field("fee_date", "Choose a valid date."))
}

pub fn fee_amount_text(value: Option<Dec4>) -> Result<Dec4> {
    let value = value
        .ok_or_else(|| Error::field("amount", "Enter the amount as a number, like 1250.00."))?;
    fee_amount(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_dates_keep_the_day_or_use_the_last_day() {
        let start = Date::new(2026, 1, 31).unwrap();
        let dates: Vec<String> = (0..4)
            .map(|i| month_date(start, i, 31).unwrap().to_string())
            .collect();
        assert_eq!(
            dates,
            ["2026-01-31", "2026-02-28", "2026-03-31", "2026-04-30"]
        );
        let year_end = Date::new(2026, 11, 30).unwrap();
        let dates: Vec<String> = (0..3)
            .map(|i| month_date(year_end, i, 30).unwrap().to_string())
            .collect();
        assert_eq!(dates, ["2026-11-30", "2026-12-30", "2027-01-30"]);
    }

    #[test]
    fn a_project_type_has_one_value_and_two_flags() {
        assert_eq!(BillingType::Hourly.flags(), (true, false));
        assert_eq!(BillingType::Fixed.flags(), (true, true));
        assert_eq!(BillingType::Nonbillable.flags(), (false, false));
        assert_eq!(
            BillingType::from_flags(false, false),
            BillingType::Nonbillable
        );
        assert_eq!(BillingType::parse("fixed_fee").unwrap(), BillingType::Fixed);
    }

    #[test]
    fn next_run_dates_follow_the_frequency() {
        let from = Date::new(2026, 3, 4).unwrap();
        let anchor = Date::new(2026, 1, 31).unwrap();
        assert_eq!(
            next_run_date("daily", 1, from, anchor).unwrap().to_string(),
            "2026-03-05"
        );
        assert_eq!(
            next_run_date("weekly", 2, from, anchor)
                .unwrap()
                .to_string(),
            "2026-03-18"
        );
        assert_eq!(
            next_run_date("monthly", 1, anchor, anchor)
                .unwrap()
                .to_string(),
            "2026-02-28"
        );
        assert_eq!(
            next_run_date("yearly", 1, from, anchor)
                .unwrap()
                .to_string(),
            "2027-01-31"
        );
    }

    #[test]
    fn file_kinds_are_named_by_the_ending() {
        assert!(is_image("a.PNG"));
        assert!(is_pdf("b.pdf"));
        assert!(is_document("c.docx"));
        assert_eq!(file_size_display(512).unwrap(), "512 B");
        assert_eq!(file_size_display(1536).unwrap(), "1.5 KB");
        assert_eq!(file_size_display(2 * 1024 * 1024).unwrap(), "2 MB");
    }
}
