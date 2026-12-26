//! Rules of reminders: late fees, the text of a reminder, and the small date labels of the old
//! template filters.

use twb_core::{Date, Dec4, Error, Result};

/// The two kinds of late fee (`reminder_policy_levels.late_fee_type`).
pub const LATE_FEE_TYPES: [&str; 2] = ["fixed", "percent_annual"];

/// The old service capped the yearly rate at 100 %.
const MAX_ANNUAL_PERCENT: i64 = 100;

pub fn late_fee_type_ok(text: &str) -> bool {
    LATE_FEE_TYPES.contains(&text)
}

/// A text of the old choice: empty is none, else one of the two.
pub fn clean_late_fee_type(text: Option<&str>) -> Result<Option<String>> {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if !late_fee_type_ok(text) {
        return Err(Error::field(
            "late_fee_type",
            "Choose fixed or annual percent, or none.",
        ));
    }
    Ok(Some(text.to_owned()))
}

/// The half-up rounding to hundredths of a positive fraction: `numerator / denominator` in cents,
/// returned as a Dec4.
fn cents_of_fraction(numerator: i128, denominator: i128) -> Dec4 {
    let cents = (numerator * 2 + denominator) / (denominator * 2);
    Dec4::from_raw((cents as i64) * 100)
}

/// The late fee that one level adds (old `_apply_late_fee`). `days_since_due` is negative before
/// the due date.
pub fn added_fee(
    kind: Option<&str>,
    value: Option<Dec4>,
    total: Dec4,
    days_since_due: i64,
) -> Result<Dec4> {
    let (Some(kind), Some(value)) = (kind, value) else {
        return Ok(Dec4::ZERO);
    };
    if value <= Dec4::ZERO {
        return Ok(Dec4::ZERO);
    }
    match kind {
        "fixed" => Ok(value),
        "percent_annual" => {
            let cap = Dec4::from_int(MAX_ANNUAL_PERCENT)?;
            let rate = if value > cap { cap } else { value };
            let days = i128::from(days_since_due.max(1));
            // base * rate% / 365 * days, rounded half-up to the cent.
            // raw units are ten-thousandths: fee = base.raw * rate.raw * days /
            // (1e4 * 1e4 * 100 * 365); in hundredths that is numerator / (1e4 * 1e4 * 365).
            let numerator = i128::from(total.raw()) * i128::from(rate.raw()) * days;
            let denominator = 1_0000_i128 * 1_0000 * 365;
            Ok(cents_of_fraction(numerator, denominator))
        }
        _ => Ok(Dec4::ZERO),
    }
}

/// The subject of a reminder mail (old `_reminder_subject`).
pub fn reminder_subject(display_number: &str, days_offset: i64) -> String {
    let days = days_offset.abs();
    let plural = if days != 1 { "s" } else { "" };
    if days_offset >= 0 {
        format!("Payment reminder – invoice {display_number} ({days} day{plural} overdue)")
    } else {
        format!("Upcoming invoice due – {display_number} (due in {days} day{plural})")
    }
}

/// Signed days from today to a date (old `days_until` template filter).
pub fn days_until(today: Date, date: Option<Date>) -> Option<i64> {
    date.map(|date| date.days_since(today))
}

/// A due date in words (old `relative_due_label` template filter).
pub fn relative_due_label(today: Date, date: Option<Date>) -> String {
    let Some(date) = date else {
        return String::new();
    };
    let delta = date.days_since(today);
    if delta < 0 {
        let days = -delta;
        let plural = if days != 1 { "s" } else { "" };
        format!("Overdue ({days} day{plural})")
    } else if delta == 0 {
        "Today".to_owned()
    } else if delta == 1 {
        "Tomorrow".to_owned()
    } else if delta <= 7 {
        format!("In {delta} days")
    } else {
        date.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    fn money(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    #[test]
    fn a_fixed_late_fee_adds_its_amount() {
        let fee = added_fee(Some("fixed"), Some(money("2.50")), money("100"), 5).unwrap();
        assert_eq!(fee, money("2.50"));
        let none = added_fee(Some("fixed"), Some(money("0")), money("100"), 5).unwrap();
        assert_eq!(none, Dec4::ZERO);
        assert_eq!(
            added_fee(None, Some(money("2.50")), money("100"), 5).unwrap(),
            Dec4::ZERO
        );
    }

    #[test]
    fn annual_interest_is_daily_capped_at_a_hundred_percent_and_rounded_half_up() {
        // 10 % a year on 1000 for 10 days = 1000 * 0.10 / 365 * 10 = 2.7397... -> 2.74
        let fee = added_fee(Some("percent_annual"), Some(money("10")), money("1000"), 10).unwrap();
        assert_eq!(fee, money("2.74"));
        // Before the due date one day counts.
        let one = added_fee(Some("percent_annual"), Some(money("10")), money("1000"), -3).unwrap();
        assert_eq!(one, money("0.27"));
        // 200 % is capped at 100 %: 1000 * 1 / 365 * 365 = 1000.
        let capped = added_fee(
            Some("percent_annual"),
            Some(money("200")),
            money("1000"),
            365,
        )
        .unwrap();
        assert_eq!(capped, money("1000"));
        assert_eq!(
            added_fee(Some("other"), Some(money("10")), money("1000"), 10).unwrap(),
            Dec4::ZERO
        );
    }

    #[test]
    fn the_late_fee_types_are_fixed_and_percent_annual() {
        assert_eq!(LATE_FEE_TYPES, ["fixed", "percent_annual"]);
        assert_eq!(
            clean_late_fee_type(Some(" fixed ")).unwrap().as_deref(),
            Some("fixed")
        );
        assert_eq!(clean_late_fee_type(Some("")).unwrap(), None);
        assert!(clean_late_fee_type(Some("weekly")).is_err());
    }

    #[test]
    fn a_reminder_subject_says_the_days() {
        assert_eq!(
            reminder_subject("INV-7", 0),
            "Payment reminder – invoice INV-7 (0 days overdue)"
        );
        assert_eq!(
            reminder_subject("INV-7", 1),
            "Payment reminder – invoice INV-7 (1 day overdue)"
        );
        assert_eq!(
            reminder_subject("INV-7", -3),
            "Upcoming invoice due – INV-7 (due in 3 days)"
        );
        assert_eq!(
            reminder_subject("INV-7", -1),
            "Upcoming invoice due – INV-7 (due in 1 day)"
        );
    }

    #[test]
    fn relative_due_labels_are_the_old_ones() {
        let today = day("2026-03-04");
        assert_eq!(days_until(today, Some(day("2026-03-01"))), Some(-3));
        assert_eq!(days_until(today, Some(day("2026-03-04"))), Some(0));
        assert_eq!(days_until(today, None), None);
        assert_eq!(
            relative_due_label(today, Some(day("2026-03-01"))),
            "Overdue (3 days)"
        );
        assert_eq!(
            relative_due_label(today, Some(day("2026-03-03"))),
            "Overdue (1 day)"
        );
        assert_eq!(relative_due_label(today, Some(day("2026-03-04"))), "Today");
        assert_eq!(
            relative_due_label(today, Some(day("2026-03-05"))),
            "Tomorrow"
        );
        assert_eq!(
            relative_due_label(today, Some(day("2026-03-07"))),
            "In 3 days"
        );
        assert_eq!(
            relative_due_label(today, Some(day("2026-03-20"))),
            "2026-03-20"
        );
        assert_eq!(relative_due_label(today, None), "");
    }
}
