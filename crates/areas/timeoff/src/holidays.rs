//! Public holidays by country and region, from `data/holidays.json` (in the program).
//!
//! The rules are simple: a fixed day, a day from Easter Sunday, the n-th weekday of a month,
//! the first weekday on or after a day, or the weekday before a day. An observed rule moves a
//! holiday that falls on a weekend.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::{Date, Error, Result};

#[derive(Debug, Deserialize)]
struct DataFile {
    #[allow(dead_code)]
    license: String,
    #[allow(dead_code)]
    source: String,
    countries: Vec<CountryDef>,
}

#[derive(Debug, Deserialize, Clone)]
struct CountryDef {
    code: String,
    name: String,
    #[serde(default)]
    rules: Vec<RuleDef>,
    #[serde(default)]
    regions: Vec<RegionDef>,
}

#[derive(Debug, Deserialize, Clone)]
struct RegionDef {
    code: String,
    name: String,
    #[serde(default)]
    rules: Vec<RuleDef>,
}

#[derive(Debug, Deserialize, Clone)]
struct RuleDef {
    name: String,
    kind: String,
    #[serde(default)]
    month: u32,
    #[serde(default)]
    day: u32,
    #[serde(default)]
    offset: i64,
    #[serde(default)]
    weekday: u32,
    #[serde(default)]
    nth: i32,
    #[serde(default, alias = "from")]
    from_year: Option<i32>,
    #[serde(default, alias = "to")]
    to_year: Option<i32>,
    /// The regions that do not have this day (for example Easter Monday in Scotland).
    #[serde(default)]
    except_regions: Vec<String>,
    /// The years in which this rule does not give a day (a one-time move takes its place).
    #[serde(default)]
    except_years: Vec<i32>,
    observed: Option<String>,
}

/// A country in the holiday picker, with the regions that have extra days.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CountryInfo {
    pub code: String,
    pub name: String,
    pub regions: Vec<RegionInfo>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct RegionInfo {
    pub code: String,
    pub name: String,
}

/// One holiday on one day.
#[derive(Debug, Clone, Serialize, TS)]
pub struct HolidayOccurrence {
    pub date: Date,
    pub name: String,
    pub region: Option<String>,
}

static DATA: OnceLock<std::result::Result<DataFile, String>> = OnceLock::new();

fn data() -> Result<&'static DataFile> {
    let parsed = DATA.get_or_init(|| {
        serde_json::from_str::<DataFile>(include_str!("../data/holidays.json"))
            .map_err(|e| e.to_string())
    });
    parsed
        .as_ref()
        .map_err(|e| Error::internal(format!("holiday data: {e}")))
}

pub fn countries() -> Result<Vec<CountryInfo>> {
    Ok(data()?
        .countries
        .iter()
        .map(|c| CountryInfo {
            code: c.code.clone(),
            name: c.name.clone(),
            regions: c
                .regions
                .iter()
                .map(|r| RegionInfo {
                    code: r.code.clone(),
                    name: r.name.clone(),
                })
                .collect(),
        })
        .collect())
}

fn easter_sunday(year: i32) -> (u32, u32) {
    // Anonymous Gregorian algorithm.
    let y = year as i64;
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = ((h + l - 7 * m + 114) / 31) as u32;
    let day = (((h + l - 7 * m + 114) % 31) + 1) as u32;
    (month, day)
}

fn last_day_of_month(year: i32, month: u32) -> Result<u32> {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let next_first = Date::new(next_year, next_month, 1)?;
    Ok(next_first.add_days(-1).day())
}

fn nth_weekday(year: i32, month: u32, weekday: u32, nth: i32) -> Result<Option<Date>> {
    if !(1..=7).contains(&weekday) || nth == 0 {
        return Err(Error::internal("holiday rule with a bad weekday"));
    }
    let target = (weekday - 1) as i64;
    let first = Date::new(year, month, 1)?;
    let first_wd = first.weekday_from_monday() as i64;
    let first_match = first.add_days((target - first_wd).rem_euclid(7));
    if nth > 0 {
        let date = first_match.add_days((nth as i64 - 1) * 7);
        Ok((date.month() == month).then_some(date))
    } else if nth == -1 {
        let last_day = last_day_of_month(year, month)? as i64;
        let shift = (last_day - first_match.day() as i64) / 7 * 7;
        Ok(Some(first_match.add_days(shift)))
    } else {
        Err(Error::internal("holiday rule with a bad nth"))
    }
}

fn weekday_on_or_after(year: i32, month: u32, day: u32, weekday: u32) -> Result<Option<Date>> {
    if !(1..=7).contains(&weekday) {
        return Err(Error::internal("holiday rule with a bad weekday"));
    }
    let start = Date::new(year, month, day)?;
    let target = (weekday - 1) as i64;
    let diff = (target - start.weekday_from_monday() as i64).rem_euclid(7);
    Ok(Some(start.add_days(diff)))
}

fn weekday_before(year: i32, month: u32, day: u32, weekday: u32) -> Result<Option<Date>> {
    if !(1..=7).contains(&weekday) {
        return Err(Error::internal("holiday rule with a bad weekday"));
    }
    let before = Date::new(year, month, day)?.add_days(-1);
    let target = (weekday - 1) as i64;
    let diff = (before.weekday_from_monday() as i64 - target).rem_euclid(7);
    Ok(Some(before.add_days(-diff)))
}

fn rule_date(rule: &RuleDef, year: i32) -> Result<Option<Date>> {
    if rule.from_year.is_some_and(|from| year < from) || rule.to_year.is_some_and(|to| year > to) {
        return Ok(None);
    }
    if rule.except_years.contains(&year) {
        return Ok(None);
    }
    match rule.kind.as_str() {
        "fixed" => Ok(Date::new(year, rule.month, rule.day).ok()),
        // A fixed day that moves to the day before when it falls on a Sunday (NL King's Day).
        "fixed_sunday_before" => {
            let Some(date) = Date::new(year, rule.month, rule.day).ok() else {
                return Ok(None);
            };
            if date.weekday_from_monday() == 6 {
                Ok(Some(date.add_days(-1)))
            } else {
                Ok(Some(date))
            }
        }
        "easter" => {
            let (month, day) = easter_sunday(year);
            let easter = Date::new(year, month, day)?;
            Ok(Some(easter.add_days(rule.offset)))
        }
        "nth_weekday" => nth_weekday(year, rule.month, rule.weekday, rule.nth),
        // The first weekday of the month, but the 1st when that is a Friday (IE St Brigid's Day).
        "nth_weekday_friday_first" => {
            let first = Date::new(year, rule.month, 1)?;
            if first.weekday_from_monday() == 4 {
                Ok(Some(first))
            } else {
                nth_weekday(year, rule.month, rule.weekday, rule.nth)
            }
        }
        "weekday_on_or_after" => weekday_on_or_after(year, rule.month, rule.day, rule.weekday),
        "weekday_before" => weekday_before(year, rule.month, rule.day, rule.weekday),
        other => Err(Error::internal(format!("holiday rule kind {other}"))),
    }
}

struct Pending {
    date: Date,
    name: String,
    region: Option<String>,
    observed: Option<String>,
}

fn find_country<'a>(all: &'a DataFile, code: &str) -> Result<&'a CountryDef> {
    all.countries
        .iter()
        .find(|c| c.code.eq_ignore_ascii_case(code.trim()))
        .ok_or_else(|| Error::field("country", "This country is not in the list."))
}

fn find_region<'a>(country: &'a CountryDef, code: &str) -> Result<&'a RegionDef> {
    country
        .regions
        .iter()
        .find(|r| r.code.eq_ignore_ascii_case(code.trim()))
        .ok_or_else(|| Error::field("region", "This region is not in the list."))
}

/// The holidays of a country (and a region, when given) between two days, both included.
pub fn occurrences(
    country_code: &str,
    region_code: Option<&str>,
    start: Date,
    end: Date,
) -> Result<Vec<HolidayOccurrence>> {
    if end < start {
        return Err(Error::field(
            "end_date",
            "The end date is before the start date.",
        ));
    }
    if start.year() < 1900 || end.year() > 2100 {
        return Err(Error::invalid("Choose years between 1900 and 2100."));
    }
    let all = data()?;
    let country = find_country(all, country_code)?;
    let region = match region_code.map(str::trim).filter(|r| !r.is_empty()) {
        Some(code) => Some(find_region(country, code)?),
        None => None,
    };
    let mut pending: Vec<Pending> = Vec::new();
    let mut rules: Vec<(&RuleDef, Option<String>)> =
        country.rules.iter().map(|r| (r, None)).collect();
    if let Some(region) = region {
        rules.extend(region.rules.iter().map(|r| (r, Some(region.code.clone()))));
    }
    // One year before and after catches an observed day that moves over New Year.
    let asked_region = region.map(|r| r.code.as_str());
    for year in (start.year() - 1)..=(end.year() + 1) {
        for (rule, scope) in &rules {
            if let Some(code) = asked_region
                && rule
                    .except_regions
                    .iter()
                    .any(|except| except.eq_ignore_ascii_case(code))
            {
                continue;
            }
            if let Some(date) = rule_date(rule, year)? {
                pending.push(Pending {
                    date,
                    name: rule.name.clone(),
                    region: scope.clone(),
                    observed: rule.observed.clone(),
                });
            }
        }
    }
    let mut seen: HashSet<(Date, String, Option<String>)> = HashSet::new();
    let mut out: Vec<HolidayOccurrence> = Vec::new();
    let mut dates: HashSet<Date> = HashSet::new();
    for p in &pending {
        if seen.insert((p.date, p.name.clone(), p.region.clone())) {
            dates.insert(p.date);
            out.push(HolidayOccurrence {
                date: p.date,
                name: p.name.clone(),
                region: p.region.clone(),
            });
        }
    }
    let mut extra: Vec<HolidayOccurrence> = Vec::new();
    for p in &pending {
        let Some(mode) = p.observed.as_deref() else {
            continue;
        };
        let weekday = p.date.weekday_from_monday();
        if weekday < 5 {
            continue;
        }
        let mut observed = match mode {
            "us_federal" => {
                if weekday == 5 {
                    p.date.add_days(-1)
                } else {
                    p.date.add_days(1)
                }
            }
            "next_weekday" => {
                if weekday == 5 {
                    p.date.add_days(2)
                } else {
                    p.date.add_days(1)
                }
            }
            _ => continue,
        };
        if mode == "next_weekday" {
            while dates.contains(&observed) {
                observed = observed.add_days(1);
            }
        }
        dates.insert(observed);
        let name = format!("{} (observed)", p.name);
        if seen.insert((observed, name.clone(), p.region.clone())) {
            extra.push(HolidayOccurrence {
                date: observed,
                name,
                region: p.region.clone(),
            });
        }
    }
    out.extend(extra);
    out.retain(|h| h.date >= start && h.date <= end);
    out.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn easter_and_country_rules_are_right() {
        let belgium = occurrences("BE", None, date("2026-01-01"), date("2026-12-31")).unwrap();
        let names: Vec<(String, String)> = belgium
            .iter()
            .map(|h| (h.date.to_string(), h.name.clone()))
            .collect();
        assert!(names.contains(&("2026-04-06".into(), "Easter Monday".into())));
        assert!(names.contains(&("2026-05-14".into(), "Ascension Day".into())));
        assert!(names.contains(&("2026-05-25".into(), "Whit Monday".into())));
        assert_eq!(belgium.len(), 10);
    }

    #[test]
    fn regions_add_days_and_observed_moves_weekend_days() {
        let bavaria =
            occurrences("DE", Some("BY"), date("2026-01-01"), date("2026-12-31")).unwrap();
        assert!(
            bavaria
                .iter()
                .any(|h| h.name == "Epiphany" && h.date == date("2026-01-06"))
        );
        assert!(
            bavaria
                .iter()
                .any(|h| h.name == "Corpus Christi" && h.date == date("2026-06-04"))
        );
        let berlin = occurrences("DE", Some("BE"), date("2026-01-01"), date("2026-12-31")).unwrap();
        assert!(!berlin.iter().any(|h| h.name == "Epiphany"));
        assert!(berlin.iter().any(|h| h.name == "International Women's Day"));

        let us = occurrences("US", None, date("2026-01-01"), date("2026-12-31")).unwrap();
        assert!(
            us.iter()
                .any(|h| h.name == "Independence Day (observed)" && h.date == date("2026-07-03"))
        );
        assert!(
            us.iter()
                .any(|h| h.name == "Thanksgiving Day" && h.date == date("2026-11-26"))
        );

        let uk = occurrences("GB", Some("SCT"), date("2027-12-01"), date("2027-12-31")).unwrap();
        assert!(
            uk.iter()
                .any(|h| h.name == "Christmas Day (observed)" && h.date == date("2027-12-27"))
        );
        assert!(
            uk.iter()
                .any(|h| h.name == "Boxing Day (observed)" && h.date == date("2027-12-28"))
        );
    }

    #[test]
    fn unknown_country_or_bad_dates_are_refused() {
        assert!(occurrences("XX", None, date("2026-01-01"), date("2026-12-31")).is_err());
        assert!(occurrences("BE", Some("ZZ"), date("2026-01-01"), date("2026-12-31")).is_err());
        assert!(occurrences("BE", None, date("2026-12-31"), date("2026-01-01")).is_err());
    }

    fn year(country: &str, region: Option<&str>, from: &str, to: &str) -> Vec<(String, String)> {
        occurrences(country, region, date(from), date(to))
            .unwrap()
            .into_iter()
            .map(|h| (h.date.to_string(), h.name))
            .collect()
    }

    #[test]
    fn the_repaired_holiday_days_of_the_open_list() {
        // NL King's Day on a Sunday moves to 26 April.
        for y in ["2025", "2031"] {
            let nl = year("NL", None, &format!("{y}-04-01"), &format!("{y}-04-30"));
            assert!(
                nl.contains(&(format!("{y}-04-26"), "King's Day".into())),
                "{y}: {nl:?}"
            );
            assert!(
                !nl.iter().any(|(d, _)| d == &format!("{y}-04-27")),
                "{y}: {nl:?}"
            );
        }
        // IE St Brigid's Day is 1 February when that is a Friday (2030); else the first Monday.
        let ie = year("IE", None, "2030-02-01", "2030-02-10");
        assert!(
            ie.contains(&("2030-02-01".into(), "St. Brigid's Day".into())),
            "{ie:?}"
        );
        let ie = year("IE", None, "2026-02-01", "2026-02-10");
        assert!(
            ie.contains(&("2026-02-02".into(), "St. Brigid's Day".into())),
            "{ie:?}"
        );
        // IT 4 October from 2026.
        assert!(
            !year("IT", None, "2025-10-01", "2025-10-31")
                .iter()
                .any(|(_, n)| n.contains("Francis"))
        );
        assert!(
            year("IT", None, "2026-10-01", "2026-10-31")
                .iter()
                .any(|(d, _)| d == "2026-10-04")
        );
        // PL 24 December from 2025.
        assert!(
            !year("PL", None, "2024-12-01", "2024-12-31")
                .iter()
                .any(|(d, _)| d == "2024-12-24")
        );
        assert!(
            year("PL", None, "2025-12-01", "2025-12-31")
                .iter()
                .any(|(d, _)| d == "2025-12-24")
        );
        // Scotland has no Easter Monday; England has it.
        let sct = year("GB", Some("SCT"), "2026-01-01", "2026-12-31");
        assert!(!sct.iter().any(|(_, n)| n == "Easter Monday"), "{sct:?}");
        let eng = year("GB", Some("ENG"), "2026-01-01", "2026-12-31");
        assert!(
            eng.contains(&("2026-04-06".into(), "Easter Monday".into())),
            "{eng:?}"
        );
        // DE-MV 8 March only from 2023.
        assert!(
            !year("DE", Some("MV"), "2022-03-01", "2022-03-10")
                .iter()
                .any(|(_, n)| n.contains("Women"))
        );
        assert!(
            year("DE", Some("MV"), "2023-03-01", "2023-03-10")
                .iter()
                .any(|(d, _)| d == "2023-03-08")
        );
        // GB one-time days.
        let gb = |y: &str| {
            year(
                "GB",
                Some("ENG"),
                &format!("{y}-01-01"),
                &format!("{y}-12-31"),
            )
        };
        let g2020 = gb("2020");
        assert!(g2020.iter().any(|(d, _)| d == "2020-05-08"), "{g2020:?}");
        assert!(!g2020.iter().any(|(d, _)| d == "2020-05-04"), "{g2020:?}");
        let g2022 = gb("2022");
        for day in ["2022-06-02", "2022-06-03", "2022-09-19"] {
            assert!(g2022.iter().any(|(d, _)| d == day), "{day}: {g2022:?}");
        }
        assert!(!g2022.iter().any(|(d, _)| d == "2022-05-30"), "{g2022:?}");
        assert!(gb("2023").iter().any(|(d, _)| d == "2023-05-08"));
    }
}
