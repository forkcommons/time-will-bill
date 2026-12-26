//! The small rules of planning, on exact numbers: hours, rates, percentages, the deadline risk,
//! the AI reply parser and the linear forecast of logged hours.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;
use twb_core::{Date, Dec4, Result};

/// Seconds as hours with two decimals (`_seconds_to_hours`).
pub fn hours_of(seconds: i64) -> Result<Dec4> {
    if seconds <= 0 {
        return Ok(Dec4::ZERO);
    }
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// Billable hours as a share of the total, in percent with one decimal (`UtilizationService`).
pub fn utilization_rate(billable: Dec4, total: Dec4) -> Result<Dec4> {
    if total <= Dec4::ZERO {
        return Ok(Dec4::ZERO);
    }
    billable.percent_of(total, 1)
}

/// A percentage rounded to a whole number and kept between 0 and 100 (`_clamp_percent`).
pub fn clamp_percent(value: Dec4) -> i64 {
    let rounded = value
        .round_to(0)
        .map(|d| d.raw() / Dec4::SCALE)
        .unwrap_or(0);
    rounded.clamp(0, 100)
}

/// A whole number from a Dec4 already rounded to whole.
pub fn whole(value: Dec4) -> i64 {
    value.raw() / Dec4::SCALE
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "DeadlineRisk")]
pub enum DeadlineRisk {
    NoData,
    OnTrack,
    AtRisk,
    Overdue,
}

/// `_compute_deadline_risk`: how the projected finish compares with the deadline.
pub fn deadline_risk(
    velocity: Dec4,
    projected: Option<Date>,
    deadline: Option<Date>,
) -> DeadlineRisk {
    if velocity <= Dec4::ZERO || projected.is_none() {
        return DeadlineRisk::NoData;
    }
    let Some(deadline) = deadline else {
        return DeadlineRisk::OnTrack;
    };
    let delta = projected.map(|d| d.days_since(deadline)).unwrap_or(0);
    if delta <= 0 {
        DeadlineRisk::OnTrack
    } else if delta <= 7 {
        DeadlineRisk::AtRisk
    } else {
        DeadlineRisk::Overdue
    }
}

/// `_truthy_param`: `1`, `true`, `yes` or `on`, any case.
pub fn truthy(value: Option<&str>) -> bool {
    matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// `_parse_ai_json`: strips ```json fences and reads the model's JSON object.
pub fn parse_ai_json(content: &str) -> Option<Map<String, Value>> {
    if content.trim().is_empty() {
        return None;
    }
    let text = content.trim();
    let mut candidate: Option<&str> = None;
    if let Some(open) = text.find("```") {
        let mut rest = &text[open + 3..];
        if let Some(after_json) = rest.strip_prefix("json") {
            rest = after_json;
        }
        rest = rest.trim_start();
        if let Some(close) = rest.find("```") {
            let inner = rest[..close].trim();
            if let (Some(start), Some(end)) = (inner.find('{'), inner.rfind('}'))
                && start < end
            {
                candidate = Some(&inner[start..=end]);
            }
        }
    }
    let slice = match candidate {
        Some(c) => c,
        None => {
            let start = text.find('{')?;
            let end = text.rfind('}')?;
            if start >= end {
                return None;
            }
            &text[start..=end]
        }
    };
    match serde_json::from_str::<Value>(slice) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// A Dec4 as a double, only for the statistics of a chart forecast.
pub fn to_f64(value: Dec4) -> f64 {
    value.raw() as f64 / Dec4::SCALE as f64
}

/// A non-negative double with two decimals, as Python `round(x, 2)` shows it.
pub fn dec_2dp(value: f64) -> Result<Dec4> {
    if !value.is_finite() || value <= 0.0 {
        return Ok(Dec4::ZERO);
    }
    Dec4::parse(&format!("{value:.2}"))
}

/// A double with four decimals, clamped at zero above and below.
pub fn dec_4dp(value: f64) -> Result<Dec4> {
    if !value.is_finite() {
        return Ok(Dec4::ZERO);
    }
    let text = format!("{value:.4}");
    Dec4::parse(&text).map(|d| if d.is_negative() { Dec4::ZERO } else { d })
}

/// Simple linear regression forecast with approximate 80% confidence bands
/// (`MetricsService.linear_forecast_with_bands`). Values are already rounded as the old one.
pub fn linear_forecast_with_bands(
    values: &[f64],
    forecast_days: i64,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let count = forecast_days.max(0) as usize;
    let n = values.len();
    if n < 2 {
        let avg = values.first().copied().unwrap_or(0.0);
        return (
            vec![dec_round(avg, 4); count],
            vec![dec_round(avg * 0.85, 4); count],
            vec![dec_round(avg * 1.15, 4); count],
        );
    }
    let xs: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let mean_x = xs.iter().sum::<f64>() / n as f64;
    let mean_y = values.iter().sum::<f64>() / n as f64;
    let num: f64 = xs
        .iter()
        .zip(values)
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .sum();
    let den: f64 = xs.iter().map(|x| (x - mean_x) * (x - mean_x)).sum();
    let den = if den == 0.0 { 1.0 } else { den };
    let slope = num / den;
    let intercept = mean_y - slope * mean_x;
    let residuals: Vec<f64> = (0..n)
        .map(|i| values[i] - (intercept + slope * xs[i]))
        .collect();
    let variance = residuals.iter().map(|r| r * r).sum::<f64>() / (n - 2).max(1) as f64;
    let std_err = variance.max(0.0).sqrt();
    let mut forecast = Vec::with_capacity(count);
    let mut lower = Vec::with_capacity(count);
    let mut upper = Vec::with_capacity(count);
    for i in 1..=forecast_days {
        let x = (n - 1) as f64 + i as f64;
        let pred = intercept + slope * x;
        let band = 1.28 * std_err * (1.0 + i as f64 / n as f64).sqrt();
        forecast.push(dec_round(pred.max(0.0), 2));
        lower.push(dec_round((pred - band).max(0.0), 2));
        upper.push(dec_round((pred + band).max(0.0), 2));
    }
    (forecast, lower, upper)
}

fn dec_round(value: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    (value * factor).round() / factor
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
    fn helpers_round_like_the_old_program() {
        assert_eq!(hours_of(5400).unwrap(), d("1.5"));
        assert_eq!(hours_of(1000).unwrap(), d("0.28"));
        assert_eq!(hours_of(0).unwrap(), Dec4::ZERO);
        assert_eq!(utilization_rate(d("6"), d("8")).unwrap(), d("75"));
        assert_eq!(utilization_rate(d("2"), d("3")).unwrap(), d("66.7"));
        assert_eq!(utilization_rate(d("1"), Dec4::ZERO).unwrap(), Dec4::ZERO);
        assert_eq!(clamp_percent(d("125")), 100);
        assert_eq!(clamp_percent(d("-3")), 0);
        assert_eq!(clamp_percent(d("79.6")), 80);
        assert_eq!(
            deadline_risk(Dec4::ZERO, Some(day("2026-03-10")), None),
            DeadlineRisk::NoData
        );
        assert_eq!(
            deadline_risk(d("2"), Some(day("2026-03-10")), None),
            DeadlineRisk::OnTrack
        );
        assert_eq!(
            deadline_risk(d("2"), Some(day("2026-03-10")), Some(day("2026-03-08"))),
            DeadlineRisk::AtRisk
        );
        assert_eq!(
            deadline_risk(d("2"), Some(day("2026-03-16")), Some(day("2026-03-08"))),
            DeadlineRisk::Overdue
        );
    }

    #[test]
    fn the_ai_reply_is_read_with_or_without_fences() {
        let fenced = "```json\n{\"narrative\": \"ok\", \"risks\": [\"a\"]}\n```";
        let parsed = parse_ai_json(fenced).unwrap();
        assert_eq!(parsed["narrative"], "ok");
        let plain = "Here it is: {\"narrative\":\"fine\",\"recommendations\":[]} done";
        assert_eq!(parse_ai_json(plain).unwrap()["narrative"], "fine");
        assert!(parse_ai_json("no json here").is_none());
        assert!(parse_ai_json("[1, 2]").is_none());
        assert!(parse_ai_json("").is_none());
    }

    #[test]
    fn a_flat_series_becomes_a_flat_forecast() {
        let (data, lower, upper) = linear_forecast_with_bands(&[8.0, 8.0, 8.0], 2);
        assert_eq!(data, vec![8.0, 8.0]);
        assert_eq!(lower, vec![8.0, 8.0]);
        assert_eq!(upper, vec![8.0, 8.0]);
        let (data, lower, upper) = linear_forecast_with_bands(&[4.0], 2);
        assert_eq!(data, vec![4.0, 4.0]);
        assert_eq!(lower, vec![3.4, 3.4]);
        assert_eq!(upper, vec![4.6, 4.6]);
        let (data, lower, upper) = linear_forecast_with_bands(&[1.0, 2.0, 3.0, 4.0], 1);
        assert_eq!(data, vec![5.0]);
        assert_eq!(lower, vec![5.0]);
        assert_eq!(upper, vec![5.0]);
        let (data, lower, upper) = linear_forecast_with_bands(&[1.0, 2.0, 3.0, 5.0], 1);
        assert_eq!(data, vec![6.0]);
        assert_eq!(lower, vec![5.45]);
        assert_eq!(upper, vec![6.55]);
        let (data, lower, upper) = linear_forecast_with_bands(&[0.0, 0.0, 8.0], 3);
        assert_eq!(data, vec![10.67, 14.67, 18.67]);
        assert_eq!(lower, vec![5.84, 9.27, 12.75]);
        assert_eq!(upper, vec![15.49, 20.06, 24.58]);
    }
}
