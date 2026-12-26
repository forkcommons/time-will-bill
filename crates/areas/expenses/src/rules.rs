//! The rules of an expense and its category, as `app/models/expense.py`,
//! `app/models/expense_category.py` and `app/utils/i18n_helpers.py`, on exact numbers.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Result};

/// The four states of an expense.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ExpenseStatus")]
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

/// The ten categories the old expense form offered, in its order.
pub const LEGACY_CATEGORIES: [&str; 10] = [
    "travel",
    "meals",
    "accommodation",
    "supplies",
    "software",
    "equipment",
    "services",
    "marketing",
    "training",
    "other",
];

/// The payment methods of the old `Expense.get_payment_methods`.
pub const PAYMENT_METHODS: [&str; 7] = [
    "cash",
    "credit_card",
    "debit_card",
    "bank_transfer",
    "company_card",
    "paypal",
    "other",
];

pub fn is_approved(status: Status) -> bool {
    status == Status::Approved
}

pub fn is_rejected(status: Status) -> bool {
    status == Status::Rejected
}

/// Reimbursed and with the day it was marked.
pub fn is_reimbursed(reimbursed: bool, reimbursed_at: Option<twb_core::Instant>) -> bool {
    reimbursed && reimbursed_at.is_some()
}

/// Invoiced and on an invoice.
pub fn is_invoiced(invoiced: bool, invoice_id: Option<i64>) -> bool {
    invoiced && invoice_id.is_some()
}

/// Amount with tax, as `Expense.total_amount`.
pub fn total_amount(amount: Dec4, tax_amount: Dec4) -> Result<Dec4> {
    amount.add(tax_amount)
}

/// Comma-separated tags as the old `Expense.tag_list`.
pub fn tag_list(tags: Option<&str>) -> Vec<String> {
    tags.map(|t| {
        t.split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

/// Tags kept comma-separated, as the old `tags` column.
pub fn join_tags(tags: &[String]) -> Option<String> {
    let clean: Vec<&str> = tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    if clean.is_empty() {
        None
    } else {
        Some(clean.join(", "))
    }
}

/// A text without its outer spaces; empty becomes none.
pub fn clean(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// A tax percentage as the old `parse_tax_rate`: comma or point, 0 to 100, four decimals.
pub fn parse_tax_rate(text: &str) -> Result<Dec4> {
    let raw = text.trim();
    if raw.is_empty() {
        return Err(Error::invalid("Tax rate must be a number"));
    }
    let fixed = if raw.contains(',') {
        if raw.contains('.') || raw.matches(',').count() != 1 {
            return Err(Error::invalid("Tax rate must be a number"));
        }
        raw.replace(',', ".")
    } else {
        raw.to_owned()
    };
    let rate = Dec4::parse(&fixed).map_err(|_| Error::invalid("Tax rate must be a number"))?;
    let hundred = Dec4::from_int(100)?;
    if rate < Dec4::ZERO || rate > hundred {
        return Err(Error::invalid("Tax rate must be between 0 and 100"));
    }
    Ok(rate)
}

/// What a budget has used so far, as `ExpenseCategory.get_budget_utilization`.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Utilization {
    pub spent: Dec4,
    pub budget_amount: Dec4,
    pub utilization_percent: Dec4,
    pub remaining_amount: Dec4,
    pub over_threshold: bool,
}

/// Budget use of a period. `None` when there is no budget or it is zero.
pub fn utilization(
    spent: Dec4,
    budget: Dec4,
    threshold_percent: i64,
) -> Result<Option<Utilization>> {
    if budget <= Dec4::ZERO {
        return Ok(None);
    }
    let utilization_percent = spent.percent_of(budget, 2)?;
    let remaining = budget.sub(spent)?;
    // As the old float test, but exact: spent / budget * 100 >= threshold.
    let over_threshold =
        spent.raw() as i128 * 100 >= budget.raw() as i128 * threshold_percent as i128;
    Ok(Some(Utilization {
        spent,
        budget_amount: budget,
        utilization_percent,
        remaining_amount: remaining,
        over_threshold,
    }))
}

/// The first day of the period of `today`: `monthly`, `quarterly` or `yearly`.
pub fn period_start(today: Date, period: &str) -> Option<Date> {
    let month = match period.trim().to_ascii_lowercase().as_str() {
        "monthly" => today.month(),
        "quarterly" => {
            let quarter = (today.month() - 1) / 3 + 1;
            (quarter - 1) * 3 + 1
        }
        "yearly" => 1,
        _ => return None,
    };
    Date::new(today.year(), month, 1).ok()
}

/// The lowercased name of a category, up to 50 characters: the old `legacy_key`.
pub fn legacy_key(name: &str) -> String {
    name.trim().to_lowercase().chars().take(50).collect()
}

/// Python's `str.title()`, as the old screens showed categories and methods.
pub fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut after_letter = false;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if after_letter {
                out.extend(ch.to_lowercase());
            } else {
                out.extend(ch.to_uppercase());
            }
            after_letter = true;
        } else {
            out.push(ch);
            after_letter = false;
        }
    }
    out
}

/// The display name of an expense status (`get_expense_status_display`).
pub fn status_display(status: &str) -> String {
    match status {
        "pending" => "Pending".to_owned(),
        "approved" => "Approved".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "reimbursed" => "Reimbursed".to_owned(),
        other => title_case(other),
    }
}

/// The statuses with their display names (`get_expense_statuses`).
pub fn statuses_with_names() -> Vec<(&'static str, &'static str)> {
    vec![
        ("pending", "Pending"),
        ("approved", "Approved"),
        ("rejected", "Rejected"),
        ("reimbursed", "Reimbursed"),
    ]
}

/// The display name of a legacy category (`get_expense_category_display`).
pub fn category_display(category: &str) -> String {
    match category {
        "travel" => "Travel".to_owned(),
        "meals" => "Meals".to_owned(),
        "accommodation" => "Accommodation".to_owned(),
        "supplies" => "Supplies".to_owned(),
        "software" => "Software".to_owned(),
        "equipment" => "Equipment".to_owned(),
        "services" => "Services".to_owned(),
        "marketing" => "Marketing".to_owned(),
        "training" => "Training".to_owned(),
        "other" => "Other".to_owned(),
        other => title_case(other),
    }
}

/// The categories with their display names (`get_expense_categories` in i18n_helpers).
pub fn categories_with_names() -> Vec<(&'static str, &'static str)> {
    vec![
        ("travel", "Travel"),
        ("meals", "Meals"),
        ("accommodation", "Accommodation"),
        ("supplies", "Supplies"),
        ("software", "Software"),
        ("equipment", "Equipment"),
        ("services", "Services"),
        ("marketing", "Marketing"),
        ("training", "Training"),
        ("other", "Other"),
    ]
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
    fn a_budget_utilization_is_exact_and_flags_the_threshold() {
        let u = utilization(d("750"), d("1000"), 80).unwrap().unwrap();
        assert_eq!(u.utilization_percent, d("75"));
        assert_eq!(u.remaining_amount, d("250"));
        assert!(!u.over_threshold);
        let over = utilization(d("800"), d("1000"), 80).unwrap().unwrap();
        assert_eq!(over.utilization_percent, d("80"));
        assert!(over.over_threshold);
        let third = utilization(d("100"), d("300"), 80).unwrap().unwrap();
        assert_eq!(third.utilization_percent, d("33.33"));
        assert!(utilization(d("10"), Dec4::ZERO, 80).unwrap().is_none());
    }

    #[test]
    fn a_budget_period_starts_on_the_first_day() {
        let today = day("2026-05-20");
        assert_eq!(period_start(today, "monthly"), Some(day("2026-05-01")));
        assert_eq!(period_start(today, "quarterly"), Some(day("2026-04-01")));
        assert_eq!(period_start(today, "yearly"), Some(day("2026-01-01")));
        assert_eq!(period_start(today, "weekly"), None);
    }

    #[test]
    fn a_tax_rate_takes_a_comma_or_a_point_and_refuses_more_than_100() {
        assert_eq!(parse_tax_rate("19").unwrap(), d("19"));
        assert_eq!(parse_tax_rate("19,5").unwrap(), d("19.5"));
        assert_eq!(parse_tax_rate("8.875").unwrap(), d("8.875"));
        assert!(parse_tax_rate("101").is_err());
        assert!(parse_tax_rate("-1").is_err());
        assert!(parse_tax_rate("1,2,3").is_err());
        assert!(parse_tax_rate("abc").is_err());
    }

    #[test]
    fn tags_split_and_join_and_displays_are_title_case() {
        assert_eq!(tag_list(Some("one, two ,, three")), ["one", "two", "three"]);
        assert_eq!(
            join_tags(&[" one ".to_owned(), String::new(), "two".to_owned()]),
            Some("one, two".to_owned())
        );
        assert_eq!(join_tags(&[]), None);
        assert_eq!(title_case("credit_card"), "Credit_Card");
        assert_eq!(title_case("MEALS"), "Meals");
        assert_eq!(status_display("pending"), "Pending");
        assert_eq!(category_display("meals"), "Meals");
        assert_eq!(legacy_key("  Travel  "), "travel");
        assert_eq!(legacy_key(&"A".repeat(80)).len(), 50);
        assert_eq!(category_display("mystery"), "Mystery");
        assert_eq!(categories_with_names().len(), 10);
    }

    #[test]
    fn the_old_choices_are_kept() {
        assert_eq!(LEGACY_CATEGORIES.len(), 10);
        assert_eq!(PAYMENT_METHODS.len(), 7);
        assert_eq!(statuses_with_names().len(), 4);
        assert!(is_reimbursed(
            true,
            Some(twb_core::Instant::parse("2026-03-04T10:00:00Z").unwrap())
        ));
        assert!(!is_reimbursed(true, None));
        assert!(is_invoiced(true, Some(3)));
        assert!(!is_invoiced(true, None));
        assert_eq!(total_amount(d("10"), d("2.5")).unwrap(), d("12.5"));
    }
}
