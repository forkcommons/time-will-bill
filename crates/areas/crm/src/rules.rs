//! The rules of leads, deals, their activities and the leaderboards, as the old models and
//! services (`app/models/lead.py`, `deal.py`, `gamification.py`, `app/services/gamification_service.py`).

use twb_core::{Date, Dec4, Error, Instant, Result, Tz};

pub const LEAD_STATUSES: [&str; 5] = ["new", "contacted", "qualified", "converted", "lost"];

pub const PIPELINE_STAGES: [&str; 6] = [
    "prospecting",
    "qualification",
    "proposal",
    "negotiation",
    "closed_won",
    "closed_lost",
];

/// Deal status values the old column and comments know.
pub const DEAL_STATUSES: [&str; 4] = ["open", "won", "lost", "cancelled"];

/// The activity types a person chooses in the form.
pub const ACTIVITY_TYPES: [&str; 4] = ["note", "call", "email", "meeting"];

pub const ACTIVITY_STATUSES: [&str; 3] = ["completed", "pending", "scheduled"];

pub const LEADERBOARD_TYPES: [&str; 5] = [
    "time_tracked",
    "tasks_completed",
    "points",
    "streak",
    "projects_completed",
];

pub const LEADERBOARD_PERIODS: [&str; 4] = ["daily", "weekly", "monthly", "all_time"];

/// The default leaderboard the old program makes when there is none.
pub const DEFAULT_LEADERBOARD: (&str, &str, &str) =
    ("Weekly Hours", "Hours tracked this week", "weekly");

pub fn clean(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

pub fn required(field: &'static str, label: &str, text: Option<&str>) -> Result<String> {
    match clean(text) {
        Some(value) => Ok(value),
        None => Err(Error::field(field, format!("{label} is required."))),
    }
}

pub fn check_status(status: &str) -> Result<String> {
    let value = status.trim();
    if LEAD_STATUSES.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::field(
            "status",
            "Choose new, contacted, qualified, converted or lost.",
        ))
    }
}

pub fn check_stage(stage: &str) -> Result<String> {
    let value = stage.trim();
    if PIPELINE_STAGES.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::field(
            "stage",
            format!("stage must be one of: {}", PIPELINE_STAGES.join(", ")),
        ))
    }
}

pub fn check_deal_status(status: &str) -> Result<String> {
    let value = status.trim();
    if DEAL_STATUSES.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::field(
            "status",
            "Choose open, won, lost or cancelled.",
        ))
    }
}

pub fn check_activity_type(value: &str) -> Result<String> {
    let value = value.trim();
    if ACTIVITY_TYPES.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::field("type", "Choose note, call, email or meeting."))
    }
}

pub fn check_activity_status(value: &str) -> Result<String> {
    let value = value.trim();
    if ACTIVITY_STATUSES.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::field(
            "status",
            "Choose completed, pending or scheduled.",
        ))
    }
}

pub fn check_currency(code: &str) -> Result<String> {
    let value = code.trim().to_ascii_uppercase();
    if twb_core::is_currency(&value) {
        Ok(value)
    } else {
        Err(Error::field(
            "currency_code",
            "Choose a currency code of three letters, like EUR.",
        ))
    }
}

pub fn check_probability(probability: i64) -> Result<i64> {
    if (0..=100).contains(&probability) {
        Ok(probability)
    } else {
        Err(Error::field(
            "probability",
            "Win probability must be between 0 and 100.",
        ))
    }
}

/// The old `Lead.full_name`: first and last name, trimmed.
pub fn full_name(first: &str, last: &str) -> String {
    format!("{} {}", first.trim(), last.trim())
        .trim()
        .to_owned()
}

/// The old `Lead.display_name`: the full name, with the company in brackets when there is one.
pub fn display_name(full_name: &str, company_name: Option<&str>) -> String {
    match clean(company_name) {
        Some(company) => format!("{full_name} ({company})"),
        None => full_name.to_owned(),
    }
}

/// The old `Deal.weighted_value`: value * probability / 100, exact to four decimals.
/// Without a value it is zero.
pub fn weighted_value(value: Option<Dec4>, probability: Option<i64>) -> Result<Dec4> {
    match value {
        Some(value) if !value.is_zero() => {
            let probability = probability.unwrap_or(50);
            value.percent(Dec4::from_int(probability)?, 4)
        }
        _ => Ok(Dec4::ZERO),
    }
}

/// The old `_resolve_owner_id`: only an admin may assign a lead or a deal to another person.
pub fn resolve_owner(is_admin: bool, own_id: i64, requested: Option<i64>) -> i64 {
    match requested {
        Some(id) if is_admin => id,
        _ => own_id,
    }
}

/// The tags as the old `to_dict` gave them: the stored text split at the commas.
pub fn tags_list(text: Option<&str>) -> Vec<String> {
    text.map(|t| {
        t.split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

/// The tags stored as one text.
pub fn tags_text(tags: &[String]) -> Option<String> {
    let cleaned: Vec<&str> = tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    (!cleaned.is_empty()).then(|| cleaned.join(","))
}

pub fn is_converted(
    converted_to_client_id: Option<i64>,
    converted_to_deal_id: Option<i64>,
) -> bool {
    converted_to_client_id.is_some() || converted_to_deal_id.is_some()
}

pub fn is_lost(status: &str) -> bool {
    status == "lost"
}

pub fn is_open(status: &str) -> bool {
    status == "open"
}

pub fn is_won(status: &str) -> bool {
    status == "won"
}

/// The `SCORE_UNITS` of the old gamification service.
pub fn score_unit_for(leaderboard_type: &str) -> &'static str {
    match leaderboard_type {
        "time_tracked" => "hours",
        "tasks_completed" => "tasks",
        "projects_completed" => "projects",
        "points" => "pts",
        "streak" => "days",
        _ => "pts",
    }
}

/// A time span in which a leaderboard counts: the first and the last instant, both counted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Period {
    pub start: Instant,
    pub end: Instant,
}

/// The old `_get_period_dates`, on the office clock. `today` and `now` are the office date and
/// instant; the spans are whole local days (or months), as stored before.
pub fn period_dates(period: &str, now: Instant, today: Date, tz: Tz) -> Result<Period> {
    let start_of =
        |date: Date| -> Result<Instant> { Instant::from_local(date, chrono::NaiveTime::MIN, tz) };
    let end_of = |date: Date| -> Result<Instant> {
        Instant::from_local(
            date,
            chrono::NaiveTime::from_hms_opt(23, 59, 59).unwrap_or(chrono::NaiveTime::MIN),
            tz,
        )
    };
    match period {
        "daily" => Ok(Period {
            start: start_of(today)?,
            end: end_of(today)?,
        }),
        "weekly" => {
            let start = today.add_days(-i64::from(today.weekday_from_monday()));
            Ok(Period {
                start: start_of(start)?,
                end: end_of(start.add_days(6))?,
            })
        }
        "monthly" => {
            let first = Date::new(today.year(), today.month(), 1)?;
            let next = if today.month() == 12 {
                Date::new(today.year() + 1, 1, 1)?
            } else {
                Date::new(today.year(), today.month() + 1, 1)?
            };
            Ok(Period {
                start: start_of(first)?,
                end: end_of(next.add_days(-1))?,
            })
        }
        "all_time" => Ok(Period {
            start: start_of(Date::new(2000, 1, 1)?)?,
            end: now,
        }),
        // As the old `_get_period_dates`: anything else counts all time.
        _ => Ok(Period {
            start: start_of(Date::new(2000, 1, 1)?)?,
            end: now,
        }),
    }
}

/// The old `_get_streak`: days in a row, up to today, with a time entry.
pub fn streak_of(found_dates: &[Date], today: Date) -> i64 {
    let mut streak = 0;
    let mut day = today;
    for _ in 0..365 {
        if found_dates.contains(&day) {
            streak += 1;
            day = day.add_days(-1);
        } else {
            break;
        }
    }
    streak
}

#[cfg(test)]
mod tests {
    use super::*;
    use twb_core::time::zone;

    fn d(s: &str) -> Dec4 {
        Dec4::parse(s).unwrap()
    }

    #[test]
    fn weighted_value_is_value_times_probability() {
        assert_eq!(weighted_value(None, Some(50)).unwrap(), Dec4::ZERO);
        assert_eq!(
            weighted_value(Some(Dec4::ZERO), Some(50)).unwrap(),
            Dec4::ZERO
        );
        assert_eq!(weighted_value(Some(d("1000")), Some(50)).unwrap(), d("500"));
        assert_eq!(
            weighted_value(Some(d("123.45")), Some(33)).unwrap(),
            d("40.7385")
        );
        assert_eq!(weighted_value(Some(d("10")), None).unwrap(), d("5"));
    }

    #[test]
    fn period_spans_follow_the_office_clock() {
        let tz = zone("Europe/Berlin").unwrap();
        let now = Instant::parse("2026-03-04T10:00:00Z").unwrap();
        let today = now.date_in(tz);
        let daily = period_dates("daily", now, today, tz).unwrap();
        assert_eq!(daily.start, Instant::parse("2026-03-03T23:00:00Z").unwrap());
        assert_eq!(daily.end, Instant::parse("2026-03-04T22:59:59Z").unwrap());
        let weekly = period_dates("weekly", now, today, tz).unwrap();
        assert_eq!(
            weekly.start,
            Instant::parse("2026-03-01T23:00:00Z").unwrap()
        );
        assert_eq!(weekly.end, Instant::parse("2026-03-08T22:59:59Z").unwrap());
        let monthly = period_dates("monthly", now, today, tz).unwrap();
        assert_eq!(
            monthly.start,
            Instant::parse("2026-02-28T23:00:00Z").unwrap()
        );
        assert_eq!(monthly.end, Instant::parse("2026-03-31T21:59:59Z").unwrap());
        let all = period_dates("all_time", now, today, tz).unwrap();
        assert_eq!(all.start, Instant::parse("1999-12-31T23:00:00Z").unwrap());
        assert_eq!(all.end, now);
    }

    #[test]
    fn a_streak_counts_days_in_a_row() {
        let today = Date::parse("2026-03-04").unwrap();
        let dates = vec![
            Date::parse("2026-03-04").unwrap(),
            Date::parse("2026-03-03").unwrap(),
            Date::parse("2026-03-01").unwrap(),
        ];
        assert_eq!(streak_of(&dates, today), 2);
        assert_eq!(streak_of(&[], today), 0);
    }

    #[test]
    fn tags_are_split_and_joined() {
        assert_eq!(
            tags_list(Some("tag1, tag2,,")),
            vec!["tag1".to_owned(), "tag2".to_owned()]
        );
        assert!(tags_list(None).is_empty());
        assert_eq!(
            tags_text(&[" a ".to_owned(), String::new(), "b".to_owned()]),
            Some("a,b".to_owned())
        );
        assert_eq!(tags_text(&[]), None);
    }

    #[test]
    fn only_an_admin_assigns_to_another_person() {
        assert_eq!(resolve_owner(false, 7, Some(9)), 7);
        assert_eq!(resolve_owner(false, 7, None), 7);
        assert_eq!(resolve_owner(true, 7, Some(9)), 9);
        assert_eq!(resolve_owner(true, 7, None), 7);
    }
}
