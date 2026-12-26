//! The rules of mileage entries, per diem claims, per diem rates and GPS tracks.
//! Numbers are exact (`Dec4`). The old program and the compare results are the reference:
//! distance x rate, double for a round trip, per diem days minus meals, never below zero.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Result};

type Day = Date;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ClaimStatus")]
pub enum Status {
    Pending,
    Approved,
    Rejected,
    Reimbursed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::Rejected => "rejected",
            Status::Reimbursed => "reimbursed",
        }
    }

    pub fn parse(text: &str) -> Result<Status> {
        Ok(match text.trim() {
            "pending" => Status::Pending,
            "approved" => Status::Approved,
            "rejected" => Status::Rejected,
            "reimbursed" => Status::Reimbursed,
            _ => {
                return Err(Error::field(
                    "status",
                    "Choose pending, approved, rejected or reimbursed.",
                ));
            }
        })
    }

    pub fn all() -> [Status; 4] {
        [
            Status::Pending,
            Status::Approved,
            Status::Rejected,
            Status::Reimbursed,
        ]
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

const KM_TO_MILES_NUM: i128 = 621_371;
const KM_TO_MILES_DEN: i128 = 1_000_000;

/// Half away from zero, as `core::Dec4`.
fn div_round(n: i128, d: i128) -> i128 {
    let q = n / d;
    let r = n % d;
    if r.unsigned_abs() * 2 >= d.unsigned_abs() {
        q + n.signum() * d.signum()
    } else {
        q
    }
}

fn narrow(v: i128) -> Result<Dec4> {
    i64::try_from(v)
        .map(Dec4::from_raw)
        .map_err(|_| Error::invalid("This number is too large."))
}

/// The amount of one way: distance x rate, rounded once to the decimals of the currency.
pub fn amount(distance_km: Dec4, rate_per_km: Dec4, currency: &str) -> Result<Dec4> {
    distance_km.mul_round(rate_per_km, twb_core::currency_decimals(currency))
}

/// The amount including the return journey of a round trip.
pub fn total_amount(calculated_amount: Dec4, is_round_trip: bool, currency: &str) -> Result<Dec4> {
    let total = if is_round_trip {
        calculated_amount.add(calculated_amount)?
    } else {
        calculated_amount
    };
    total.round_currency(currency)
}

/// The distance including the return journey of a round trip.
pub fn total_distance_km(distance_km: Dec4, is_round_trip: bool) -> Result<Dec4> {
    if is_round_trip {
        distance_km.add(distance_km)
    } else {
        Ok(distance_km)
    }
}

/// Kilometres to miles (0.621371), rounded to two decimals as the old column.
pub fn distance_miles(distance_km: Dec4) -> Result<Dec4> {
    let raw = distance_km.raw() as i128;
    let raw4 = div_round(raw * KM_TO_MILES_NUM, KM_TO_MILES_DEN);
    narrow(raw4)?.round_to(2)
}

/// The per diem amount: days x rates minus provided meals, never below zero, rounded once to the
/// decimals of the currency.
#[allow(clippy::too_many_arguments)]
pub fn per_diem_amount(
    full_day_rate: Dec4,
    full_days: i64,
    half_day_rate: Dec4,
    half_days: i64,
    breakfast_deduction: Dec4,
    breakfast_provided: i64,
    lunch_deduction: Dec4,
    lunch_provided: i64,
    dinner_deduction: Dec4,
    dinner_provided: i64,
    currency: &str,
) -> Result<Dec4> {
    let times = |rate: Dec4, count: i64| -> Result<Dec4> {
        if count == 0 {
            return Ok(Dec4::ZERO);
        }
        rate.mul(Dec4::from_int(count)?)
    };
    let mut amount = times(full_day_rate, full_days)?
        .add(times(half_day_rate, half_days)?)?
        .sub(times(breakfast_deduction, breakfast_provided)?)?
        .sub(times(lunch_deduction, lunch_provided)?)?
        .sub(times(dinner_deduction, dinner_provided)?)?;
    amount = amount.round_currency(currency)?;
    if amount.is_negative() {
        amount = Dec4::ZERO;
    }
    Ok(amount)
}

/// Full days plus half days as a number: 2 full + 1 half = 2.5.
pub fn total_days(full_days: i64, half_days: i64) -> Result<Dec4> {
    let half = Dec4::from_int(half_days)?.div_to(Dec4::from_int(2)?, 4)?;
    Dec4::from_int(full_days)?.add(half)
}

/// Number of calendar days of a trip, both ends counted.
pub fn trip_duration(start: Date, end: Date) -> i64 {
    end.days_since(start) + 1
}

/// Minutes after midnight from "HH:MM" or "HH:MM:SS".
pub fn parse_time(text: &str) -> Result<i32> {
    let bad = || Error::field("time", "Enter a time, like 09:30.");
    let t = text.trim();
    let mut parts = t.split(':');
    let hour: i32 = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
    let minute: i32 = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
    if let Some(seconds) = parts.next() {
        let seconds: i32 = seconds.parse().map_err(|_| bad())?;
        if !(0..60).contains(&seconds) {
            return Err(bad());
        }
    }
    if parts.next().is_some() || !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return Err(bad());
    }
    Ok(hour * 60 + minute)
}

/// "HH:MM:SS", as the old time value sent to screens.
pub fn format_time(minutes: i32) -> String {
    format!("{:02}:{:02}:00", minutes / 60, minutes % 60)
}

/// Full and half days from the dates and times (old `PerDiem.calculate_days_from_dates`).
/// Departure before 12:00 = full day, after = half day. Return after 12:00 = full day,
/// before = half day. Middle days are full days. A single day of 8 hours or more is full.
pub fn calculate_days(
    start: Day,
    end: Day,
    departure: Option<i32>,
    return_time: Option<i32>,
) -> (i64, i64) {
    if start > end {
        return (0, 0);
    }
    let days = end.days_since(start) + 1;
    let noon = 12 * 60;
    if days == 1 {
        if let (Some(dep), Some(ret)) = (departure, return_time) {
            let minutes = ret - dep;
            if minutes >= 8 * 60 {
                return (1, 0);
            }
        }
        return (0, 1);
    }
    let (mut full, mut half) = (0i64, 0i64);
    if departure.is_some_and(|t| t < noon) {
        full += 1;
    } else {
        half += 1;
    }
    if days > 2 {
        full += days - 2;
    }
    if return_time.is_some_and(|t| t >= noon) {
        full += 1;
    } else {
        half += 1;
    }
    (full, half)
}

/// Default rates of the old program, by vehicle type (example rates).
pub fn default_rates() -> serde_json::Value {
    serde_json::json!({
        "car": {"km": 0.30, "mile": 0.48, "currency": "EUR"},
        "motorcycle": {"km": 0.20, "mile": 0.32, "currency": "EUR"},
        "van": {"km": 0.35, "mile": 0.56, "currency": "EUR"},
        "truck": {"km": 0.40, "mile": 0.64, "currency": "EUR"},
    })
}

/// Currencies of the old `SUPPORTED_CURRENCIES`.
pub const SUPPORTED_CURRENCIES: &[&str] = &[
    "USD", "EUR", "GBP", "JPY", "AUD", "CAD", "CHF", "CNY", "SEK", "NOK", "DKK", "PLN", "BRL",
    "INR", "ZAR", "MXN",
];

/// Great-circle distance in km between two points (Haversine, earth radius 6371 km).
pub fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6_371.0_f64;
    let rad = |d: f64| d.to_radians();
    let (lat1, lon1, lat2, lon2) = (rad(lat1), rad(lon1), rad(lat2), rad(lon2));
    let dlat = lat2 - lat1;
    let dlon = lon2 - lon1;
    let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    r * c
}

/// Total length in km of a list of (latitude, longitude) points; `None` with fewer than two.
pub fn track_distance_km(points: &[(f64, f64)]) -> Option<f64> {
    if points.len() < 2 {
        return None;
    }
    let mut total = 0.0_f64;
    for pair in points.windows(2) {
        total += haversine_km(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
    }
    Some(total)
}

/// Kilometres as an exact number with four decimals.
pub fn dec4_km(km: f64) -> Result<Dec4> {
    if !km.is_finite() {
        return Err(Error::invalid("This distance is not a number."));
    }
    let raw = (km * 10_000.0).round() as i64;
    Ok(Dec4::from_raw(raw))
}

/// The statuses of the old program, with their English labels for screens.
pub fn status_labels() -> Vec<(&'static str, &'static str)> {
    Status::all()
        .into_iter()
        .map(|s| (s.as_str(), status_label(s)))
        .collect()
}

pub fn status_label(status: Status) -> &'static str {
    match status {
        Status::Pending => "Pending",
        Status::Approved => "Approved",
        Status::Rejected => "Rejected",
        Status::Reimbursed => "Reimbursed",
    }
}

/// "Approval notes" appended to the notes of an approved entry, as the old models did.
pub fn with_approval_notes(notes: Option<String>, approval_notes: &str) -> Option<String> {
    let extra = approval_notes.trim();
    if extra.is_empty() {
        return notes;
    }
    Some(format!(
        "{}\n\nApproval notes: {extra}",
        notes.unwrap_or_default()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec4 {
        Dec4::parse(s).unwrap()
    }

    fn day(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn a_round_trip_doubles_distance_and_amount() {
        assert_eq!(amount(d("10.5"), d("0.30"), "EUR").unwrap(), d("3.15"));
        assert_eq!(amount(d("12.345"), d("0.355"), "EUR").unwrap(), d("4.38"));
        assert_eq!(amount(d("10"), d("30"), "JPY").unwrap(), d("300"));
        assert_eq!(total_amount(d("4.38"), true, "EUR").unwrap(), d("8.76"));
        assert_eq!(total_amount(d("3.15"), false, "EUR").unwrap(), d("3.15"));
        assert_eq!(total_distance_km(d("12.345"), true).unwrap(), d("24.69"));
        assert_eq!(distance_miles(d("10.5")).unwrap(), d("6.52"));
        assert_eq!(distance_miles(d("12.345")).unwrap(), d("7.67"));
        assert_eq!(distance_miles(d("10")).unwrap(), d("6.21"));
    }

    #[test]
    fn a_per_diem_amount_never_goes_below_zero() {
        let amount = per_diem_amount(
            d("50"),
            2,
            d("25"),
            1,
            d("5.5"),
            1,
            d("10"),
            1,
            Dec4::ZERO,
            0,
            "EUR",
        )
        .unwrap();
        assert_eq!(amount, d("109.50"));
        let zero = per_diem_amount(
            d("50"),
            0,
            d("25"),
            1,
            Dec4::ZERO,
            0,
            Dec4::ZERO,
            0,
            d("30"),
            1,
            "EUR",
        )
        .unwrap();
        assert_eq!(zero, Dec4::ZERO);
        assert_eq!(total_days(2, 1).unwrap(), d("2.5"));
        assert_eq!(total_days(0, 1).unwrap(), d("0.5"));
        assert_eq!(trip_duration(day("2026-06-01"), day("2026-06-03")), 3);
    }

    #[test]
    fn days_follow_the_departure_and_return_times() {
        // Single day: 8 hours or more is a full day, otherwise half a day.
        assert_eq!(
            calculate_days(
                day("2026-06-01"),
                day("2026-06-01"),
                Some(8 * 60),
                Some(16 * 60)
            ),
            (1, 0)
        );
        assert_eq!(
            calculate_days(
                day("2026-06-01"),
                day("2026-06-01"),
                Some(8 * 60),
                Some(15 * 60 + 59)
            ),
            (0, 1)
        );
        assert_eq!(
            calculate_days(day("2026-06-01"), day("2026-06-01"), None, None),
            (0, 1)
        );
        // Three days: leave before noon full, middle day full, return at noon full.
        assert_eq!(
            calculate_days(
                day("2026-06-01"),
                day("2026-06-03"),
                Some(9 * 60),
                Some(12 * 60)
            ),
            (3, 0)
        );
        // Leave after noon = half, return before noon = half, one middle day full.
        assert_eq!(
            calculate_days(
                day("2026-06-01"),
                day("2026-06-03"),
                Some(13 * 60),
                Some(11 * 60)
            ),
            (1, 2)
        );
        // Two days: no middle day.
        assert_eq!(
            calculate_days(day("2026-06-01"), day("2026-06-02"), None, None),
            (0, 2)
        );
        assert_eq!(
            calculate_days(day("2026-06-03"), day("2026-06-01"), None, None),
            (0, 0)
        );
        assert_eq!(parse_time("09:30").unwrap(), 570);
        assert_eq!(parse_time("9:30:15").unwrap(), 570);
        assert_eq!(format_time(570), "09:30:00");
        assert!(parse_time("25:00").is_err());
        assert!(parse_time("noon").is_err());
    }

    #[test]
    fn gps_distance_follows_the_haversine_formula() {
        // One degree of latitude is about 111.19 km on the 6371 km earth.
        let km = haversine_km(50.0, 4.0, 51.0, 4.0);
        assert!((km - 111.19).abs() < 0.05, "{km}");
        let total = track_distance_km(&[(50.0, 4.0), (51.0, 4.0), (52.0, 4.0)]).unwrap();
        assert!((total - 2.0 * km).abs() < 0.001);
        assert_eq!(track_distance_km(&[(50.0, 4.0)]), None);
        assert_eq!(dec4_km(10.12345).unwrap(), d("10.1235"));
    }
}
