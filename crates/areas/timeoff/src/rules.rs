//! The rules of time off: status, half days, balances with accrual and carry-over, overtime.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Result};

/// The five states of a time-off request (old `TimeOffRequestStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TimeOffRequestStatus {
    Draft,
    Submitted,
    Approved,
    Rejected,
    Cancelled,
}

impl TimeOffRequestStatus {
    pub const ALL: [TimeOffRequestStatus; 5] = [
        Self::Draft,
        Self::Submitted,
        Self::Approved,
        Self::Rejected,
        Self::Cancelled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Submitted => "submitted",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "draft" => Ok(Self::Draft),
            "submitted" => Ok(Self::Submitted),
            "approved" => Ok(Self::Approved),
            "rejected" => Ok(Self::Rejected),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(Error::field(
                "status",
                "This is not a known request status.",
            )),
        }
    }
}

impl std::fmt::Display for TimeOffRequestStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl ToSql for TimeOffRequestStatus {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for TimeOffRequestStatus {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// Parse a carry-over end date written as "MM-DD". Returns the month and the day.
pub fn parse_expiry(text: &str) -> Result<(u32, u32)> {
    let bad = || {
        Error::field(
            "carryover_expiry",
            "Enter the end date as MM-DD, for example 03-31.",
        )
    };
    let t = text.trim();
    let (m, d) = t.split_once('-').ok_or_else(bad)?;
    if m.len() != 2
        || d.len() != 2
        || !m.bytes().all(|b| b.is_ascii_digit())
        || !d.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(bad());
    }
    let month: u32 = m.parse().map_err(|_| bad())?;
    let day: u32 = d.parse().map_err(|_| bad())?;
    // A leap year lets 02-29 be a valid end date too.
    Date::new(2024, month, day).map_err(|_| bad())?;
    Ok((month, day))
}

/// Whether carried-over hours are still usable on `as_of`. No end date: the whole year.
pub fn carryover_valid(expiry: Option<&str>, as_of: Date) -> bool {
    let Some(text) = expiry else {
        return true;
    };
    let Ok((month, day)) = parse_expiry(text) else {
        return false;
    };
    (as_of.month(), as_of.day()) <= (month, day)
}

/// One approved request with its hours, for the balance of a leave type.
#[derive(Debug, Clone, Copy)]
pub struct UsedRequest {
    pub start_date: Date,
    pub requested_hours: Dec4,
}

/// The rules of a leave type that make its balance.
#[derive(Debug, Clone)]
pub struct Entitlement {
    pub annual_allowance_hours: Option<Dec4>,
    pub accrual_hours_per_month: Option<Dec4>,
    pub carryover_max_hours: Option<Dec4>,
    pub carryover_expiry: Option<String>,
}

/// The numbers of one leave type on one date.
#[derive(Debug, Clone, Copy)]
pub struct BalanceParts {
    /// The yearly entitlement: the annual allowance, else 12 months of accrual.
    pub allowance_hours: Option<Dec4>,
    /// What has been earned up to the date (the whole annual allowance, or the months accrued).
    pub accrued_hours: Option<Dec4>,
    pub used_hours: Dec4,
    pub carried_over_hours: Dec4,
    pub remaining_hours: Option<Dec4>,
}

/// The balance of one leave type on `as_of`.
///
/// - Accrual: each month adds `accrual_hours_per_month`, from month 1 to month 12.
///   When an annual allowance is set too, it caps the accrual.
/// - Annual allowance without accrual: the whole allowance is there from 1 January.
/// - Carry-over: unused hours of the year before, at most `carryover_max_hours`,
///   usable until `carryover_expiry` ("MM-DD") of the current year.
/// - Used hours: approved requests that start in the year, up to the date.
pub fn balance(ent: &Entitlement, requests: &[UsedRequest], as_of: Date) -> Result<BalanceParts> {
    let year = as_of.year();
    let year_start = Date::new(year, 1, 1)?;
    let prev_start = Date::new(year - 1, 1, 1)?;
    let prev_end = Date::new(year - 1, 12, 31)?;

    let sum_between = |from: Date, to: Date| -> Result<Dec4> {
        let values: Vec<Dec4> = requests
            .iter()
            .filter(|r| r.start_date >= from && r.start_date <= to)
            .map(|r| r.requested_hours)
            .collect();
        Dec4::sum(values)
    };
    let used_current = sum_between(year_start, as_of)?.round_to(2)?;
    let used_prev = sum_between(prev_start, prev_end)?.round_to(2)?;

    let twelve = Dec4::from_int(12)?;
    let months = Dec4::from_int(as_of.month() as i64)?;
    let annual = ent.annual_allowance_hours;
    let accrual = ent.accrual_hours_per_month;

    let allowance_hours = match (annual, accrual) {
        (Some(a), _) => Some(a),
        (None, Some(m)) => Some(m.mul_round(twelve, 2)?),
        (None, None) => None,
    };
    let accrued_hours = match (annual, accrual) {
        (Some(a), None) => Some(a),
        (Some(a), Some(m)) => {
            let earned = m.mul_round(months, 2)?;
            Some(if earned > a { a } else { earned })
        }
        (None, Some(m)) => Some(m.mul_round(months, 2)?),
        (None, None) => None,
    };
    // What the year before could really earn: an annual allowance caps the monthly accrual.
    let full_prev = match (annual, accrual) {
        (Some(a), None) => Some(a),
        (Some(a), Some(m)) => {
            let earned = m.mul_round(twelve, 2)?;
            Some(if earned > a { a } else { earned })
        }
        (None, Some(m)) => Some(m.mul_round(twelve, 2)?),
        (None, None) => None,
    };

    let mut carried = Dec4::ZERO;
    if let (Some(max), Some(prev)) = (ent.carryover_max_hours, full_prev)
        && max > Dec4::ZERO
        && carryover_valid(ent.carryover_expiry.as_deref(), as_of)
    {
        let unused = prev.sub(used_prev)?;
        if unused > Dec4::ZERO {
            carried = if unused > max { max } else { unused };
        }
    }
    carried = carried.round_to(2)?;

    let remaining_hours = match accrued_hours {
        Some(accrued) => Some(
            accrued
                .round_to(2)?
                .add(carried)?
                .sub(used_current)?
                .round_to(2)?,
        ),
        None => None,
    };
    Ok(BalanceParts {
        allowance_hours: allowance_hours.map(|v| v.round_to(2)).transpose()?,
        accrued_hours: accrued_hours.map(|v| v.round_to(2)).transpose()?,
        used_hours: used_current,
        carried_over_hours: carried,
        remaining_hours,
    })
}

/// The hours of a request over its days: workdays (Mon-Fri, no company holiday), with half days.
/// One half day off on both ends of a single day counts once.
pub fn request_hours(
    start: Date,
    end: Date,
    start_half_day: bool,
    end_half_day: bool,
    daily_hours: Dec4,
    holidays: &HashSet<Date>,
) -> Result<Dec4> {
    let halves = request_halves(start, end, start_half_day, end_half_day, holidays);
    if halves == 0 {
        return Ok(Dec4::ZERO);
    }
    let product = daily_hours.mul_round(Dec4::from_int(halves)?, 4)?;
    product.div_to(Dec4::from_int(2)?, 2)
}

/// Workday halves in [start, end]: a full day counts 2, a half day 1 (old `request_hours`).
pub fn request_halves(
    start: Date,
    end: Date,
    start_half_day: bool,
    end_half_day: bool,
    holidays: &HashSet<Date>,
) -> i64 {
    let span = end.days_since(start);
    if span < 0 {
        return 0;
    }
    let mut halves: i64 = 0;
    for i in 0..=span {
        let day = start.add_days(i);
        if day.is_weekend() || holidays.contains(&day) {
            continue;
        }
        let half = (day == start && start_half_day) || (day == end && end_half_day);
        halves += if half { 1 } else { 2 };
    }
    halves
}

/// How a person counts overtime.
#[derive(Debug, Clone)]
pub struct OvertimeSettings {
    pub standard_daily: Dec4,
    pub standard_weekly: Option<Dec4>,
    pub mode: String,
    pub include_weekends: bool,
    pub week_start_day: i64,
}

/// Overtime hours of the days worked between `start` and `end` (old `get_overtime_ytd`).
pub fn overtime_hours(
    settings: &OvertimeSettings,
    days: &[(Date, Dec4)],
    start: Date,
    end: Date,
) -> Result<Dec4> {
    let mut overtime = Dec4::ZERO;
    if settings.mode.trim().eq_ignore_ascii_case("weekly") {
        let std_week = match settings.standard_weekly {
            Some(w) if w > Dec4::ZERO => w,
            _ => settings.standard_daily.mul_round(Dec4::from_int(5)?, 2)?,
        };
        let mut weeks: BTreeMap<Date, Dec4> = BTreeMap::new();
        for (day, hours) in days {
            let week_start = day.week_start(settings.week_start_day);
            let entry = weeks.entry(week_start).or_insert(Dec4::ZERO);
            *entry = entry.add(*hours)?;
        }
        for (week_start, total) in weeks {
            let week_end = week_start.add_days(6);
            if week_start >= start && week_end <= end && total > std_week {
                overtime = overtime.add(total.sub(std_week)?)?;
            }
        }
    } else {
        for (day, hours) in days {
            if !settings.include_weekends && day.is_weekend() {
                overtime = overtime.add(*hours)?;
            } else if *hours > settings.standard_daily {
                overtime = overtime.add(hours.sub(settings.standard_daily)?)?;
            }
        }
    }
    overtime.round_to(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    fn date(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn ent(
        annual: Option<&str>,
        accrual: Option<&str>,
        max: Option<&str>,
        expiry: Option<&str>,
    ) -> Entitlement {
        Entitlement {
            annual_allowance_hours: annual.map(d),
            accrual_hours_per_month: accrual.map(d),
            carryover_max_hours: max.map(d),
            carryover_expiry: expiry.map(str::to_owned),
        }
    }

    #[test]
    fn accrual_builds_each_month_and_resets_with_the_year() {
        let e = ent(None, Some("10"), None, None);
        let b = balance(&e, &[], date("2026-03-15")).unwrap();
        assert_eq!(b.allowance_hours, Some(d("120")));
        assert_eq!(b.accrued_hours, Some(d("30")));
        assert_eq!(b.remaining_hours, Some(d("30")));
        let b = balance(&e, &[], date("2027-01-02")).unwrap();
        assert_eq!(b.accrued_hours, Some(d("10")));
    }

    #[test]
    fn carryover_is_limited_and_expires() {
        let e = ent(Some("20"), None, Some("5"), Some("03-31"));
        let used = [UsedRequest {
            start_date: date("2025-07-01"),
            requested_hours: d("12"),
        }];
        let b = balance(&e, &used, date("2026-02-01")).unwrap();
        assert_eq!(b.carried_over_hours, d("5")); // 8 unused, capped at 5
        assert_eq!(b.remaining_hours, Some(d("25")));
        let b = balance(&e, &used, date("2026-04-01")).unwrap();
        assert_eq!(b.carried_over_hours, d("0"));
        assert_eq!(b.remaining_hours, Some(d("20")));
    }

    #[test]
    fn half_days_and_weekends_make_the_hours() {
        let holidays = HashSet::new();
        // Mon-Fri, starting half day.
        let h = request_hours(
            date("2026-03-02"),
            date("2026-03-06"),
            true,
            false,
            d("8"),
            &holidays,
        )
        .unwrap();
        assert_eq!(h, d("36"));
        // One day, both halves: one half day.
        let h = request_hours(
            date("2026-03-04"),
            date("2026-03-04"),
            true,
            true,
            d("8"),
            &holidays,
        )
        .unwrap();
        assert_eq!(h, d("4"));
        // Weekend only: nothing.
        let h = request_hours(
            date("2026-03-07"),
            date("2026-03-08"),
            false,
            false,
            d("8"),
            &holidays,
        )
        .unwrap();
        assert_eq!(h, Dec4::ZERO);
    }

    #[test]
    fn overtime_is_capped_per_day_or_per_week() {
        let day_settings = OvertimeSettings {
            standard_daily: d("8"),
            standard_weekly: None,
            mode: "daily".into(),
            include_weekends: false,
            week_start_day: 1,
        };
        let days = [(date("2026-03-02"), d("11")), (date("2026-03-07"), d("2"))];
        assert_eq!(
            overtime_hours(&day_settings, &days, date("2026-03-01"), date("2026-03-08")).unwrap(),
            d("5")
        );
        let week_settings = OvertimeSettings {
            standard_daily: d("8"),
            standard_weekly: Some(d("40")),
            mode: "weekly".into(),
            include_weekends: false,
            week_start_day: 1,
        };
        let days = [
            (date("2026-03-02"), d("8")),
            (date("2026-03-03"), d("8")),
            (date("2026-03-04"), d("8")),
            (date("2026-03-05"), d("8")),
            (date("2026-03-06"), d("10")),
        ];
        assert_eq!(
            overtime_hours(
                &week_settings,
                &days,
                date("2026-03-01"),
                date("2026-03-08")
            )
            .unwrap(),
            d("2")
        );
    }
}
