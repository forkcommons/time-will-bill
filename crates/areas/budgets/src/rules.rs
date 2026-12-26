//! The rules of budgets, alerts and forecasting, on exact numbers.
//! The old program: app/utils/budget_forecasting.py and app/models/budget_alert.py.

use twb_core::{Date, Dec4, Result};

/// The four budget states of the old program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Healthy,
    Warning,
    Critical,
    OverBudget,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Healthy => "healthy",
            State::Warning => "warning",
            State::Critical => "critical",
            State::OverBudget => "over_budget",
        }
    }
}

/// The state of a budget at `percentage` used against its threshold (old `get_budget_status`).
pub fn state(percentage: Dec4, threshold_percent: i64) -> Result<State> {
    let hundred = Dec4::from_int(100)?;
    let threshold = Dec4::from_int(threshold_percent)?;
    let warning_line = threshold.mul(Dec4::parse("0.75")?)?;
    Ok(if percentage >= hundred {
        State::OverBudget
    } else if percentage >= threshold {
        State::Critical
    } else if percentage >= warning_line {
        State::Warning
    } else {
        State::Healthy
    })
}

/// The worst of two states, for a budget that has hours and money.
pub fn worse(a: State, b: State) -> State {
    fn rank(s: State) -> u8 {
        match s {
            State::Healthy => 0,
            State::Warning => 1,
            State::Critical => 2,
            State::OverBudget => 3,
        }
    }
    if rank(a) >= rank(b) { a } else { b }
}

/// The alert type for a consumed percentage, or `None` inside the safe range.
/// `hours` adds `hours_` in front, for a budget of hours.
pub fn alert_type(percentage: Dec4, threshold_percent: i64, hours: bool) -> Result<Option<String>> {
    let hundred = Dec4::from_int(100)?;
    let hundred_five = Dec4::from_int(105)?;
    let threshold = Dec4::from_int(threshold_percent)?;
    let prefix = if hours { "hours_" } else { "" };
    Ok(if percentage >= hundred_five {
        Some(format!("{prefix}over_budget"))
    } else if percentage >= hundred && percentage < hundred_five {
        Some(format!("{prefix}warning_100"))
    } else if percentage >= threshold && percentage < hundred {
        Some(format!("{prefix}warning_80"))
    } else {
        None
    })
}

/// The level of an alert type (old `create_alert`, extended for hours).
pub fn alert_level(alert_type: &str) -> &'static str {
    match alert_type.trim_start_matches("hours_") {
        "warning_80" => "warning",
        "warning_100" | "over_budget" => "critical",
        _ => "info",
    }
}

/// The old `_generate_message`, and the same words for hours and for a person or task.
pub fn alert_message(
    alert_type: &str,
    percentage: Dec4,
    budget: Dec4,
    consumed: Dec4,
    subject: &str,
    hours: bool,
) -> Result<String> {
    let p = percentage.format(1)?;
    let b = budget.format(2)?;
    let c = consumed.format(2)?;
    let base = alert_type.trim_start_matches("hours_");
    let over = consumed.sub(budget)?.max(Dec4::ZERO).format(2)?;
    Ok(match (hours, base) {
        (false, "warning_80") => {
            format!("Warning: {subject} has consumed {p}% of budget (${c} of ${b})")
        }
        (false, "warning_100") => {
            format!("Alert: {subject} has reached 100% of budget (${c} of ${b})")
        }
        (false, "over_budget") => {
            format!("Critical: {subject} is over budget by ${over} ({p}% consumed)")
        }
        (true, "warning_80") => {
            format!("Warning: {subject} has used {p}% of its hours budget ({c} of {b} h)")
        }
        (true, "warning_100") => {
            format!("Alert: {subject} has reached 100% of its hours budget ({c} of {b} h)")
        }
        (true, "over_budget") => {
            format!("Critical: {subject} is over its hours budget by {over} h ({p}% used)")
        }
        _ => "Budget alert".to_owned(),
    })
}

/// The old `_get_period_key`.
pub fn cost_period_key(day: Date, granularity: &str) -> String {
    match granularity {
        "day" => day.to_string(),
        "month" => format!("{:04}-{:02}", day.year(), day.month()),
        "week" => day.format("%G-W%V"),
        _ => day.to_string(),
    }
}

/// The key of the budget period that holds `today`: the month when the budget resets each month,
/// else `all` (one period for the whole project).
pub fn period_key(today: Date, resets_monthly: bool) -> String {
    if resets_monthly {
        format!("{:04}-{:02}", today.year(), today.month())
    } else {
        "all".to_owned()
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 30,
    }
}

/// The first and the last day of the month that holds `day`.
pub fn month_range(day: Date) -> Result<(Date, Date)> {
    let start = Date::new(day.year(), day.month(), 1)?;
    let end = Date::new(
        day.year(),
        day.month(),
        days_in_month(day.year(), day.month()),
    )?;
    Ok((start, end))
}

/// The range of the budget of `today`: `None` when it does not reset.
pub fn budget_range(today: Date, resets_monthly: bool) -> Result<Option<(Date, Date)>> {
    if resets_monthly {
        Ok(Some(month_range(today)?))
    } else {
        Ok(None)
    }
}

/// The old `_calculate_confidence`, with an exact coefficient of variation (no float).
/// `daily_costs` are the daily totals of the period, one for each day with money.
pub fn confidence(daily_costs: &[Dec4]) -> &'static str {
    let n = daily_costs.len() as i128;
    if n < 7 {
        return "low";
    }
    let sum: i128 = daily_costs.iter().map(|v| v.raw() as i128).sum();
    if sum == 0 {
        return "low";
    }
    let sum2: i128 = daily_costs.iter().map(|v| (v.raw() as i128).pow(2)).sum();
    // n * sum2 - sum^2 = n * (n - 1) * sample variance. Compare without floats:
    // cv < c  <=>  (n * sum2 - sum^2) * n < c^2 * sum^2 * (n - 1).
    let spread = match n
        .checked_mul(sum2)
        .and_then(|q| q.checked_sub(sum.checked_mul(sum)?))
    {
        Some(v) if v >= 0 => v,
        _ => return "low",
    };
    let half_rhs = sum
        .checked_mul(sum)
        .and_then(|s| s.checked_mul(n - 1))
        .map(|v| v / 4);
    let full_rhs = sum.checked_mul(sum).and_then(|s| s.checked_mul(n - 1));
    let lhs = spread.checked_mul(n);
    match (lhs, half_rhs, full_rhs) {
        (Some(l), Some(h), Some(_)) if l < h => "high",
        (Some(l), _, Some(f)) if l < f => "medium",
        _ => "low",
    }
}

/// The old trend words of `analyze_cost_trends`.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    pub direction: &'static str,
    pub percentage: Dec4,
    pub average: Dec4,
}

/// `costs` are the rounded costs per period, in order.
pub fn trend(costs: &[Dec4]) -> Result<Trend> {
    let average = if costs.is_empty() {
        Dec4::ZERO
    } else {
        Dec4::sum(costs.iter().copied())?.div_to(Dec4::from_int(costs.len() as i64)?, 2)?
    };
    if costs.len() < 2 {
        return Ok(Trend {
            direction: "insufficient_data",
            percentage: Dec4::ZERO,
            average,
        });
    }
    let first = costs[0];
    let last = costs[costs.len() - 1];
    let percentage = if first > Dec4::ZERO {
        last.sub(first)?.percent_of(first, 1)?
    } else {
        Dec4::ZERO
    };
    let half = costs.len() / 2;
    let first_half = Dec4::sum(costs[..half].iter().copied())?;
    let second_half = Dec4::sum(costs[half..].iter().copied())?;
    let first_count = half as i128;
    let second_count = (costs.len() - half) as i128;
    let l = second_half.raw() as i128 * first_count;
    let r = first_half.raw() as i128 * second_count;
    let direction = if l * 10 > r * 11 {
        "increasing"
    } else if l * 10 < r * 9 {
        "decreasing"
    } else {
        "stable"
    };
    Ok(Trend {
        direction,
        percentage,
        average,
    })
}

/// Rounded to two decimals, as the old `round(x, 2)`.
pub fn round2(value: Dec4) -> Result<Dec4> {
    value.round_to(2)
}

/// Rounded to one decimal, as the old `round(x, 1)`.
pub fn round1(value: Dec4) -> Result<Dec4> {
    value.round_to(1)
}

/// The message of `estimate_completion_date` when there is no burn.
pub const NO_ACTIVITY_MESSAGE: &str = "No recent activity to estimate completion date";
/// The message of `estimate_completion_date` when the budget is already used up.
pub const EXHAUSTED_MESSAGE: &str = "Budget already exhausted";

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn the_state_follows_the_threshold_and_its_three_quarters() {
        assert_eq!(state(d("59.9"), 80).unwrap(), State::Healthy);
        assert_eq!(state(d("60"), 80).unwrap(), State::Warning);
        assert_eq!(state(d("79.9"), 80).unwrap(), State::Warning);
        assert_eq!(state(d("80"), 80).unwrap(), State::Critical);
        assert_eq!(state(d("99.9"), 80).unwrap(), State::Critical);
        assert_eq!(state(d("100"), 80).unwrap(), State::OverBudget);
    }

    #[test]
    fn alerts_are_given_at_eighty_one_hundred_and_over() {
        assert_eq!(alert_type(d("79.9"), 80, false).unwrap(), None);
        assert_eq!(
            alert_type(d("80"), 80, false).unwrap().as_deref(),
            Some("warning_80")
        );
        assert_eq!(
            alert_type(d("100"), 100, false).unwrap().as_deref(),
            Some("warning_100")
        );
        assert_eq!(
            alert_type(d("105"), 80, false).unwrap().as_deref(),
            Some("over_budget")
        );
        assert_eq!(
            alert_type(d("80"), 80, true).unwrap().as_deref(),
            Some("hours_warning_80")
        );
        assert_eq!(alert_level("warning_80"), "warning");
        assert_eq!(alert_level("hours_over_budget"), "critical");
    }

    #[test]
    fn alert_messages_keep_the_old_words_for_a_project() {
        assert_eq!(
            alert_message(
                "warning_80",
                d("82.5"),
                d("10000"),
                d("8250"),
                "Project",
                false
            )
            .unwrap(),
            "Warning: Project has consumed 82.5% of budget ($8250.00 of $10000.00)"
        );
        assert_eq!(
            alert_message(
                "warning_100",
                d("100"),
                d("1000"),
                d("1000"),
                "Project",
                false
            )
            .unwrap(),
            "Alert: Project has reached 100% of budget ($1000.00 of $1000.00)"
        );
        assert_eq!(
            alert_message(
                "over_budget",
                d("110"),
                d("1000"),
                d("1100"),
                "Project",
                false
            )
            .unwrap(),
            "Critical: Project is over budget by $100.00 (110.0% consumed)"
        );
        assert_eq!(
            alert_message(
                "hours_warning_80",
                d("85"),
                d("40"),
                d("34"),
                "Task Draw",
                true
            )
            .unwrap(),
            "Warning: Task Draw has used 85.0% of its hours budget (34.00 of 40.00 h)"
        );
    }

    #[test]
    fn the_period_key_is_the_month_or_all() {
        assert_eq!(period_key(day("2026-03-04"), true), "2026-03");
        assert_eq!(period_key(day("2026-03-04"), false), "all");
        assert_eq!(
            month_range(day("2026-02-10")).unwrap(),
            (day("2026-02-01"), day("2026-02-28"))
        );
        assert_eq!(
            month_range(day("2024-02-10")).unwrap(),
            (day("2024-02-01"), day("2024-02-29"))
        );
    }

    #[test]
    fn cost_periods_are_day_iso_week_or_month() {
        assert_eq!(cost_period_key(day("2026-03-04"), "day"), "2026-03-04");
        assert_eq!(cost_period_key(day("2026-03-04"), "week"), "2026-W10");
        assert_eq!(cost_period_key(day("2026-03-04"), "month"), "2026-03");
    }

    #[test]
    fn confidence_needs_seven_days_and_steady_costs() {
        assert_eq!(
            confidence(&[d("10"), d("10"), d("10"), d("10"), d("10"), d("10")]),
            "low"
        );
        let steady = vec![
            d("100"),
            d("100"),
            d("100"),
            d("100"),
            d("100"),
            d("100"),
            d("100"),
        ];
        assert_eq!(confidence(&steady), "high");
        let middle = vec![
            d("0"),
            d("100"),
            d("0"),
            d("100"),
            d("0"),
            d("100"),
            d("80"),
        ];
        assert_eq!(confidence(&middle), "medium");
        let wild = vec![
            d("0"),
            d("1000"),
            d("0"),
            d("1000"),
            d("0"),
            d("1000"),
            d("0"),
        ];
        assert_eq!(confidence(&wild), "low");
    }

    #[test]
    fn the_trend_compares_the_halves_and_the_ends() {
        let rising = trend(&[d("10"), d("10"), d("20"), d("20")]).unwrap();
        assert_eq!(rising.direction, "increasing");
        assert_eq!(rising.percentage, d("100"));
        assert_eq!(rising.average, d("15"));
        let falling = trend(&[d("20"), d("20"), d("10"), d("10")]).unwrap();
        assert_eq!(falling.direction, "decreasing");
        assert_eq!(falling.percentage, d("-50"));
        let flat = trend(&[d("10"), d("10")]).unwrap();
        assert_eq!(flat.direction, "stable");
        let one = trend(&[d("10")]).unwrap();
        assert_eq!(one.direction, "insufficient_data");
        assert_eq!(one.percentage, Dec4::ZERO);
    }
}
