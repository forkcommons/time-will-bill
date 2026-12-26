//! The rules of overtime and repeating blocks, on exact numbers.
//! The old program: app/utils/overtime.py and app/models/recurring_block.py.

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use twb_core::{Date, Dec4, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "OvertimeMode")]
pub enum Mode {
    Daily,
    Weekly,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Daily => "daily",
            Mode::Weekly => "weekly",
        }
    }

    pub fn parse(text: &str) -> Mode {
        match text.trim().to_ascii_lowercase().as_str() {
            "weekly" => Mode::Weekly,
            _ => Mode::Daily,
        }
    }
}

impl ToSql for Mode {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for Mode {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(Mode::parse(v.as_str()?))
    }
}

/// Everything that decides how hours split into normal, overtime and double time.
#[derive(Debug, Clone)]
pub struct OvertimeSettings {
    pub mode: Mode,
    pub standard_hours_per_day: Dec4,
    pub standard_hours_per_week: Option<Dec4>,
    pub include_weekends: bool,
    pub normal_factor: Dec4,
    pub overtime_factor: Dec4,
    pub double_time_factor: Dec4,
    pub double_time_after_hours: Dec4,
}

impl OvertimeSettings {
    pub fn daily_standard(&self) -> Dec4 {
        if self.standard_hours_per_day <= Dec4::ZERO {
            Dec4::from_int(8).unwrap_or(Dec4::ZERO)
        } else {
            self.standard_hours_per_day
        }
    }

    pub fn weekly_standard(&self) -> Result<Dec4> {
        match self.standard_hours_per_week {
            Some(h) if h > Dec4::ZERO => Ok(h),
            _ => self.daily_standard().mul(Dec4::from_int(5)?),
        }
    }

    /// Hours in a day after which the rest is double time. Never below the normal day.
    pub fn double_after(&self) -> Dec4 {
        let standard = self.daily_standard();
        if self.double_time_after_hours > standard {
            self.double_time_after_hours
        } else {
            standard
        }
    }

    pub fn weighted(&self, regular: Dec4, overtime: Dec4, double: Dec4) -> Result<Dec4> {
        let a = regular.mul_round(self.normal_factor, 2)?;
        let b = overtime.mul_round(self.overtime_factor, 2)?;
        let c = double.mul_round(self.double_time_factor, 2)?;
        a.add(b)?.add(c)?.round_to(2)
    }
}

/// The old `calculate_daily_overtime`: hours above the standard hours of a day, rounded to 2.
pub fn calculate_daily_overtime(total_hours: Dec4, standard_hours: Dec4) -> Result<Dec4> {
    if total_hours <= standard_hours {
        Ok(Dec4::ZERO)
    } else {
        total_hours.sub(standard_hours)?.round_to(2)
    }
}

pub fn hours(seconds: i64) -> Result<Dec4> {
    if seconds <= 0 {
        return Ok(Dec4::ZERO);
    }
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// The three levels of a single day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayParts {
    pub regular: Dec4,
    pub overtime: Dec4,
    pub double: Dec4,
    pub undertime: Dec4,
}

/// Split one day's hours into normal, overtime and double time.
/// On a weekend when weekends are not counted, all hours are overtime (and double after the daily
/// double limit).
pub fn split_day(day_hours: Dec4, weekend: bool, s: &OvertimeSettings) -> Result<DayParts> {
    let zero = Dec4::ZERO;
    if !s.include_weekends && weekend {
        let cap = s.double_after();
        let overtime = day_hours.min(cap);
        let double = day_hours.sub(overtime)?.max(zero);
        return Ok(DayParts {
            regular: zero,
            overtime: overtime.round_to(2)?,
            double: double.round_to(2)?,
            undertime: zero,
        });
    }
    let standard = s.daily_standard();
    let cap = s.double_after();
    let regular = day_hours.min(standard);
    let overtime = day_hours.min(cap).sub(regular)?.max(zero);
    let double = day_hours.sub(day_hours.min(cap))?.max(zero);
    let undertime = if day_hours < standard {
        standard.sub(day_hours)?
    } else {
        zero
    };
    Ok(DayParts {
        regular: regular.round_to(2)?,
        overtime: overtime.round_to(2)?,
        double: double.round_to(2)?,
        undertime: undertime.round_to(2)?,
    })
}

/// The hours of one period in the shape of the old `calculate_period_overtime`.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PeriodOvertime {
    pub regular_hours: Dec4,
    pub overtime_hours: Dec4,
    pub double_time_hours: Dec4,
    pub undertime_hours: Dec4,
    pub days_under: i64,
    pub total_hours: Dec4,
    pub days_with_overtime: i64,
    pub weighted_hours: Dec4,
}

/// The days of a period: the date and the finished hours of that day (zero days are left out).
pub fn period_overtime(
    days: &[(Date, Dec4)],
    period_start: Date,
    period_end: Date,
    week_start_day: i64,
    s: &OvertimeSettings,
    include_weekends: Option<bool>,
) -> Result<PeriodOvertime> {
    let mut settings = s.clone();
    if let Some(include) = include_weekends {
        settings.include_weekends = include;
    }
    if settings.mode == Mode::Weekly {
        return weekly_overtime(days, period_start, period_end, week_start_day, &settings);
    }
    let standard = settings.daily_standard();
    let mut regular = Dec4::ZERO;
    let mut overtime = Dec4::ZERO;
    let mut double = Dec4::ZERO;
    let mut undertime = Dec4::ZERO;
    let mut days_under = 0i64;
    let mut days_with_overtime = 0i64;
    for (date, hours) in days {
        if *hours <= Dec4::ZERO {
            continue;
        }
        let parts = split_day(*hours, date.is_weekend(), &settings)?;
        regular = regular.add(parts.regular)?;
        overtime = overtime.add(parts.overtime)?;
        double = double.add(parts.double)?;
        undertime = undertime.add(parts.undertime)?;
        if parts.undertime > Dec4::ZERO {
            days_under += 1;
        }
        if *hours > standard {
            days_with_overtime += 1;
        }
    }
    let total = regular.add(overtime)?.add(double)?.round_to(2)?;
    Ok(PeriodOvertime {
        regular_hours: regular.round_to(2)?,
        overtime_hours: overtime.round_to(2)?,
        double_time_hours: double.round_to(2)?,
        undertime_hours: undertime.round_to(2)?,
        days_under,
        total_hours: total,
        days_with_overtime,
        weighted_hours: settings.weighted(regular, overtime, double)?,
    })
}

#[derive(Default)]
struct WeekBucket {
    hours: Dec4,
    double: Dec4,
}

fn weekly_overtime(
    days: &[(Date, Dec4)],
    period_start: Date,
    period_end: Date,
    week_start_day: i64,
    s: &OvertimeSettings,
) -> Result<PeriodOvertime> {
    let standard_weekly = s.weekly_standard()?;
    let mut weeks: std::collections::BTreeMap<Date, WeekBucket> = std::collections::BTreeMap::new();
    for (date, hours) in days {
        if *hours <= Dec4::ZERO {
            continue;
        }
        let week = date.week_start(week_start_day);
        let hours = *hours;
        let entry = weeks.entry(week).or_default();
        entry.hours = entry.hours.add(hours)?;
        let double = hours.sub(hours.min(s.double_after()))?.max(Dec4::ZERO);
        entry.double = entry.double.add(double)?;
    }
    let mut regular = Dec4::ZERO;
    let mut overtime = Dec4::ZERO;
    let mut double = Dec4::ZERO;
    let mut undertime = Dec4::ZERO;
    let mut weeks_under = 0i64;
    let mut weeks_with_overtime = 0i64;
    for (week_start, bucket) in weeks {
        let (week_hours, week_double) = (bucket.hours, bucket.double);
        let week_end = week_start.add_days(6);
        if week_start >= period_start && week_end <= period_end {
            let non_double = week_hours.sub(week_double)?.max(Dec4::ZERO);
            let regular_week = non_double.min(standard_weekly);
            let overtime_week = non_double.sub(regular_week)?.max(Dec4::ZERO);
            let undertime_week = standard_weekly.sub(non_double)?.max(Dec4::ZERO);
            regular = regular.add(regular_week)?;
            overtime = overtime.add(overtime_week)?;
            double = double.add(week_double)?;
            undertime = undertime.add(undertime_week)?;
            if undertime_week > Dec4::ZERO {
                weeks_under += 1;
            }
            if overtime_week > Dec4::ZERO {
                weeks_with_overtime += 1;
            }
        } else {
            // A week that is not wholly inside the range counts as regular, as the old program.
            regular = regular.add(week_hours)?;
        }
    }
    let total = regular.add(overtime)?.add(double)?.round_to(2)?;
    Ok(PeriodOvertime {
        regular_hours: regular.round_to(2)?,
        overtime_hours: overtime.round_to(2)?,
        double_time_hours: double.round_to(2)?,
        undertime_hours: undertime.round_to(2)?,
        days_under: weeks_under,
        total_hours: total,
        days_with_overtime: weeks_with_overtime,
        weighted_hours: s.weighted(regular, overtime, double)?,
    })
}

/// A weekday name as the old `strftime("%A")` gave it.
pub fn weekday_name(date: Date) -> String {
    date.format("%A")
}

/// Old `get_week_start_for_date`.
pub fn week_start(date: Date, week_start_day: i64) -> Date {
    date.week_start(week_start_day)
}

/// The label of a week as the old `get_weekly_overtime_summary`.
pub fn week_label(start: Date, end: Date) -> String {
    format!("{} - {}", start.format("%b %d"), end.format("%b %d"))
}

/// The old `parse_time` of a block: "09:30" to minutes from midnight. `None` if it is not a time.
pub fn time_minutes(text: &str) -> Option<(u32, u32)> {
    let (h, m) = text.trim().split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some((h, m))
}

/// Mon..Sun of a weekday number from Monday (0 = Monday).
pub fn weekday_code(day_from_monday: u32) -> &'static str {
    ["mon", "tue", "wed", "thu", "fri", "sat", "sun"][(day_from_monday % 7) as usize]
}

/// The weekday numbers of a block's `weekdays` text ("mon,tue"). An empty list means every day.
pub fn weekday_numbers(text: Option<&str>) -> std::collections::BTreeSet<u32> {
    let mut out = std::collections::BTreeSet::new();
    for part in text.unwrap_or("").split(',') {
        let code = part.trim().to_ascii_lowercase();
        let code = code.get(..3).unwrap_or(&code);
        if let Some(index) = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .iter()
            .position(|c| *c == code)
        {
            out.insert(index as u32);
        }
    }
    out
}

/// Validate a budget factor: it cannot be negative.
pub fn factor(value: Dec4, field: &str) -> Result<Dec4> {
    if value < Dec4::ZERO {
        return Err(Error::field(field, "A factor cannot be negative."));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn settings(mode: Mode) -> OvertimeSettings {
        OvertimeSettings {
            mode,
            standard_hours_per_day: d("8"),
            standard_hours_per_week: None,
            include_weekends: true,
            normal_factor: d("1"),
            overtime_factor: d("1.5"),
            double_time_factor: d("2"),
            double_time_after_hours: d("12"),
        }
    }

    #[test]
    fn daily_overtime_is_hours_above_the_standard_day() {
        assert_eq!(calculate_daily_overtime(d("6"), d("8")).unwrap(), d("0"));
        assert_eq!(calculate_daily_overtime(d("8"), d("8")).unwrap(), d("0"));
        assert_eq!(calculate_daily_overtime(d("10"), d("8")).unwrap(), d("2"));
        assert_eq!(
            calculate_daily_overtime(d("14.5"), d("8")).unwrap(),
            d("6.5")
        );
    }

    #[test]
    fn three_levels_split_the_hours_of_a_day() {
        let s = settings(Mode::Daily);
        let p = split_day(d("13"), false, &s).unwrap();
        assert_eq!(p.regular, d("8"));
        assert_eq!(p.overtime, d("4"));
        assert_eq!(p.double, d("1"));
        assert_eq!(p.undertime, d("0"));
        assert_eq!(
            s.weighted(p.regular, p.overtime, p.double).unwrap(),
            d("16")
        );
        let short = split_day(d("6"), false, &s).unwrap();
        assert_eq!(short.regular, d("6"));
        assert_eq!(short.overtime, d("0"));
        assert_eq!(short.undertime, d("2"));
    }

    #[test]
    fn a_period_splits_each_day_and_counts_undertime() {
        let s = settings(Mode::Daily);
        let days = [
            (day("2026-03-02"), d("10")),
            (day("2026-03-03"), d("6")),
            (day("2026-03-04"), d("13")),
        ];
        let p = period_overtime(&days, day("2026-03-01"), day("2026-03-08"), 1, &s, None).unwrap();
        assert_eq!(p.regular_hours, d("22"));
        assert_eq!(p.overtime_hours, d("6"));
        assert_eq!(p.double_time_hours, d("1"));
        assert_eq!(p.undertime_hours, d("2"));
        assert_eq!(p.days_under, 1);
        assert_eq!(p.total_hours, d("29"));
        assert_eq!(p.days_with_overtime, 2);
    }

    #[test]
    fn weekend_hours_are_overtime_when_weekends_are_not_counted() {
        let s = settings(Mode::Daily);
        let days = [(day("2026-03-07"), d("13")), (day("2026-03-02"), d("8"))];
        let p = period_overtime(
            &days,
            day("2026-03-01"),
            day("2026-03-08"),
            1,
            &s,
            Some(false),
        )
        .unwrap();
        assert_eq!(p.regular_hours, d("8"));
        assert_eq!(p.overtime_hours, d("12"));
        assert_eq!(p.double_time_hours, d("1"));
        assert_eq!(p.undertime_hours, d("0"));
        assert_eq!(p.total_hours, d("21"));
    }

    #[test]
    fn weekly_mode_splits_full_weeks_at_the_weekly_standard() {
        let mut s = settings(Mode::Weekly);
        s.standard_hours_per_week = Some(d("20"));
        let days: Vec<(Date, Dec4)> = [
            "2026-03-02",
            "2026-03-03",
            "2026-03-04",
            "2026-03-05",
            "2026-03-06",
        ]
        .iter()
        .map(|text| (day(text), d("5")))
        .collect();
        let p = period_overtime(&days, day("2026-03-01"), day("2026-03-08"), 1, &s, None).unwrap();
        assert_eq!(p.regular_hours, d("20"));
        assert_eq!(p.overtime_hours, d("5"));
        assert_eq!(p.double_time_hours, d("0"));
        assert_eq!(p.total_hours, d("25"));
        assert_eq!(p.days_with_overtime, 1);
    }

    #[test]
    fn the_week_label_and_the_weekday_names_are_as_before() {
        assert_eq!(week_start(day("2026-03-04"), 1), day("2026-03-02"));
        assert_eq!(week_start(day("2026-03-04"), 0), day("2026-03-01"));
        assert_eq!(
            week_label(day("2026-03-02"), day("2026-03-08")),
            "Mar 02 - Mar 08"
        );
        assert_eq!(weekday_name(day("2026-03-04")), "Wednesday");
        assert_eq!(time_minutes("09:30"), Some((9, 30)));
        assert_eq!(time_minutes("25:00"), None);
        assert_eq!(weekday_numbers(Some("mon, wed")).len(), 2);
        assert!(weekday_numbers(None).is_empty());
        assert_eq!(weekday_code(6), "sun");
    }
}
