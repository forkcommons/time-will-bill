//! Rules of repeating bills: frequencies, the next run date, whether a template is due and the
//! parsing of the old flexible inputs.

use serde_json::Value;
use twb_core::{Date, Dec4, Error, Result};

/// The old `RECURRING_FREQUENCIES`.
pub const FREQUENCIES: [&str; 4] = ["daily", "weekly", "monthly", "yearly"];

pub fn frequency_ok(text: &str) -> bool {
    FREQUENCIES.contains(&text)
}

/// A frequency typed by a person: trimmed and lower case, when it is one of the four.
pub fn clean_frequency(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    frequency_ok(&text).then_some(text)
}

/// The next run date from the scheduled date, keeping the preferred day of `anchor` in short
/// months (old `RecurringInvoice.calculate_next_run_date`).
pub fn next_run_date(frequency: &str, interval: i64, from: Date, anchor: Date) -> Result<Date> {
    twb_prices::recurring::next_run_date(frequency, interval, from, anchor)
        .map_err(|_| Error::field("frequency", "Invalid frequency"))
}

/// A template makes a bill today when it is active, has not ended and its date has come.
pub fn should_generate_today(
    is_active: bool,
    end_date: Option<Date>,
    next_run_date: Date,
    today: Date,
) -> bool {
    is_active && end_date.is_none_or(|end| today <= end) && today >= next_run_date
}

/// Text of a JSON field: a string as it is, a number or bool as its text.
pub fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// An exact number from a JSON number or string. A comma may be the decimal mark.
pub fn dec_of(value: &Value) -> Result<Dec4> {
    let parsed = match value {
        Value::String(text) => {
            let text = text.trim();
            let text = if text.contains(',') && !text.contains('.') {
                text.replace(',', ".")
            } else {
                text.to_owned()
            };
            Dec4::parse(&text)
        }
        Value::Number(_) => serde_json::from_value::<Dec4>(value.clone())
            .map_err(|_| Error::invalid("Enter a number, like 12.50.")),
        _ => return Err(Error::invalid("Enter a number, like 12.50.")),
    };
    parsed.map_err(|_| Error::invalid("Enter a number, like 12.50."))
}

/// A tax percentage: 0 to 100, to four places (old `parse_tax_rate`).
pub fn tax_rate_of(value: &Value) -> Result<Dec4> {
    let rate = dec_of(value).map_err(|_| Error::invalid("Invalid tax rate"))?;
    if rate.is_negative() || rate > Dec4::from_int(100)? {
        return Err(Error::invalid("Invalid tax rate"));
    }
    rate.round_to(4)
}

/// A whole number from a JSON number or a numeric string.
pub fn whole_of(value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| {
                n.as_f64()
                    .filter(|f| {
                        f.fract() == 0.0
                            && *f >= i64::MIN as f64
                            && *f <= i64::MAX as f64
                    })
                    .map(|f| f as i64)
            })
            .ok_or_else(|| Error::invalid("Invalid value.")),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .map_err(|_| Error::invalid("Invalid value.")),
        _ => Err(Error::invalid("Invalid value.")),
    }
}

/// A yes or no of the old forms and the API: true/false, 1/0, on/off, yes/no, compound.
pub fn bool_of(value: &Value) -> Result<bool> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(n) if n.as_i64() == Some(0) => Ok(false),
        Value::Number(n) if n.as_i64() == Some(1) => Ok(true),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "1" | "on" | "true" | "yes" | "compound" => Ok(true),
            "0" | "off" | "false" | "no" | "" => Ok(false),
            _ => Err(Error::invalid("Value must be true, false, 1, or 0")),
        },
        _ => Err(Error::invalid("Value must be true, false, 1, or 0")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::serde_json::json;

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn the_four_frequencies_are_the_old_ones() {
        assert_eq!(FREQUENCIES, ["daily", "weekly", "monthly", "yearly"]);
        assert!(frequency_ok("monthly"));
        assert!(!frequency_ok("hourly"));
        assert_eq!(clean_frequency(" Monthly ").as_deref(), Some("monthly"));
        assert_eq!(clean_frequency("hourly"), None);
    }

    #[test]
    fn the_next_run_date_keeps_the_day_of_the_anchor() {
        let from = day("2026-03-04");
        let anchor = day("2026-01-31");
        assert_eq!(
            next_run_date("daily", 2, from, anchor).unwrap().to_string(),
            "2026-03-06"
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
        assert!(next_run_date("hourly", 1, from, anchor).is_err());
    }

    #[test]
    fn a_template_is_due_from_its_date_until_its_end() {
        let today = day("2026-03-04");
        assert!(should_generate_today(true, None, today, today));
        assert!(should_generate_today(
            true,
            Some(day("2026-03-04")),
            day("2026-03-01"),
            today
        ));
        assert!(!should_generate_today(
            true,
            Some(day("2026-03-03")),
            day("2026-03-01"),
            today
        ));
        assert!(!should_generate_today(
            false,
            None,
            day("2026-03-01"),
            today
        ));
        assert!(!should_generate_today(true, None, day("2026-03-05"), today));
    }

    #[test]
    fn the_old_inputs_are_read_flexibly() {
        assert!(bool_of(&json!(true)).unwrap());
        assert!(bool_of(&json!("on")).unwrap());
        assert!(bool_of(&json!("compound")).unwrap());
        assert!(!bool_of(&json!("0")).unwrap());
        assert!(bool_of(&json!(1)).unwrap());
        assert!(bool_of(&json!("maybe")).is_err());
        assert_eq!(
            tax_rate_of(&json!("21")).unwrap(),
            Dec4::from_int(21).unwrap()
        );
        assert_eq!(
            tax_rate_of(&json!("1,5")).unwrap(),
            Dec4::from_int(1)
                .unwrap()
                .add(Dec4::parse("0.5").unwrap())
                .unwrap()
        );
        assert!(tax_rate_of(&json!("101")).is_err());
        assert!(tax_rate_of(&json!("-1")).is_err());
        assert!(tax_rate_of(&json!("lots")).is_err());
        assert_eq!(whole_of(&json!("7")).unwrap(), 7);
        assert_eq!(whole_of(&json!(7)).unwrap(), 7);
        assert!(whole_of(&json!("seven")).is_err());
    }
}
