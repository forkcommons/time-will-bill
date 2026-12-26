//! The rules of a credit note: its statuses, numbers, tax rows and totals.
//! The old program: `app/models/payments.py` (`CreditNote`, `CreditNoteItem`) and
//! `app/services/credit_note_service.py`.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_bills::math::{self, round_ratio};
use twb_core::{Dec4, Error, Reader, Result};

use crate::store::{CreditNote, CreditNoteItem};

pub const STATUSES: [&str; 2] = ["draft", "issued"];
pub const KINDS: [&str; 3] = ["amount", "full", "partial"];

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaxLineView {
    /// `first` or `second`.
    pub kind: String,
    pub rate: Dec4,
    pub compound: bool,
    pub taxable: Dec4,
    pub amount: Dec4,
}

/// The credit note number: `{prefix}-{YYYY}-{SEQ}` with at least three digits, as the old
/// `allocate_next_credit_note_number`. The prefix is the office setting `credit_note_prefix`.
pub fn next_number(r: &Reader) -> Result<String> {
    let prefix: String = r.setting("credit_note_prefix")?;
    let prefix = prefix.trim();
    let year = r.today()?.format("%Y");
    let head = format!("{prefix}-{year}-");
    let mut q = r.prepare(
        "SELECT credit_number FROM credit_notes WHERE substr(credit_number, 1, length(?1)) = ?1",
    )?;
    let existing: Vec<String> = q
        .query_map([&head], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let tail = |n: &str| -> Option<u64> {
        let digits = n.strip_prefix(&head)?;
        if digits.len() < 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    let next = existing
        .iter()
        .filter_map(|n| tail(n))
        .max()
        .map_or(1, |m| m.saturating_add(1));
    Ok(format!("{head}{next:03}"))
}

/// A tax rate from JSON: a number or a text, 0 to 100, four decimals.
pub fn parse_tax_rate(value: &serde_json::Value) -> Result<Dec4> {
    let number = match value {
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(text) => {
            let text = text.trim().replace(',', ".");
            if text.is_empty() {
                return Err(Error::field("tax_rate", "Tax rate must be a number"));
            }
            text
        }
        _ => return Err(Error::field("tax_rate", "Tax rate must be a number")),
    };
    let rate =
        Dec4::parse(&number).map_err(|_| Error::field("tax_rate", "Tax rate must be a number"))?;
    if rate.is_negative() || rate > Dec4::from_int(100)? {
        return Err(Error::field(
            "tax_rate",
            "Tax rate must be between 0 and 100",
        ));
    }
    rate.round_to(4)
}

/// A tax rate that may be cleared with `null` or an empty text.
pub fn parse_optional_tax_rate(
    field: &'static str,
    value: &serde_json::Value,
) -> Result<Option<Dec4>> {
    if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
        return Ok(None);
    }
    parse_tax_rate(value)
        .map(Some)
        .map_err(|_| Error::field(field, "Tax rate must be a number between 0 and 100"))
}

/// A JSON boolean or the texts/numbers true, false, 1 and 0.
pub fn parse_tax_bool(field: &'static str, value: &serde_json::Value) -> Result<bool> {
    match value {
        serde_json::Value::Bool(b) => Ok(*b),
        serde_json::Value::Number(n) if n.as_i64() == Some(1) => Ok(true),
        serde_json::Value::Number(n) if n.as_i64() == Some(0) => Ok(false),
        serde_json::Value::String(s)
            if matches!(s.trim().to_lowercase().as_str(), "true" | "1") =>
        {
            Ok(true)
        }
        serde_json::Value::String(s)
            if matches!(s.trim().to_lowercase().as_str(), "false" | "0") =>
        {
            Ok(false)
        }
        _ => Err(Error::field(
            field,
            format!("{field} must be true, false, 1, or 0"),
        )),
    }
}

/// Sums of a credit note from its item rows, rounded to the decimals of its currency
/// (`CreditNote.calculate_totals` with MONEY.md 5: one rounding per rate group).
pub struct Totals {
    pub subtotal: Dec4,
    pub tax_amount: Dec4,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
}

pub fn totals_for(
    note: &CreditNote,
    items: &[CreditNoteItem],
    bill: Option<&BillTotals>,
    decimals: u32,
) -> Result<Totals> {
    if items.is_empty() {
        let subtotal = note.amount.round_to(decimals)?;
        let first = subtotal.percent(note.tax_rate, decimals)?;
        let mut second = Dec4::ZERO;
        if let Some(rate) = note.tax2_rate {
            let base = if note.tax2_compound {
                subtotal.add(first)?
            } else {
                subtotal
            };
            second = base.percent(rate, decimals)?;
        }
        let tax = first.add(second)?;
        return Ok(Totals {
            subtotal,
            tax_amount: tax,
            tax2_amount: second,
            total_amount: subtotal.add(tax)?,
        });
    }
    let lines: Vec<math::Line> = items
        .iter()
        .map(|i| math::Line {
            net: i.total_amount,
            rate: i.tax_rate,
            tax2_applies: i.tax2_applies,
            category: None,
        })
        .collect();
    let rates = math::Rates {
        rate: note.tax_rate,
        tax2_rate: note.tax2_rate,
        compound: note.tax2_compound,
        category: None,
    };
    let t = math::totals(&lines, &rates, math::Discount::default(), decimals)?;
    // A full credit of the whole bill has exactly the sums of the bill, as the old program.
    if let Some(bill) = bill
        && bill.subtotal == t.subtotal
    {
        return Ok(Totals {
            subtotal: bill.subtotal,
            tax_amount: bill.tax_amount,
            tax2_amount: bill.tax2_amount,
            total_amount: bill.total_amount,
        });
    }
    Ok(Totals {
        subtotal: t.subtotal,
        tax_amount: t.tax,
        tax2_amount: t.tax2,
        total_amount: t.total,
    })
}

/// The bill's stored sums, for the full-credit shortcut.
pub struct BillTotals {
    pub subtotal: Dec4,
    pub tax_amount: Dec4,
    pub tax2_amount: Dec4,
    pub total_amount: Dec4,
}

/// Each tax of a credit note as printed: the first-tax groups by rate, plus the second tax when
/// there is one (`CreditNote.tax_lines`).
pub fn tax_lines(
    note: &CreditNote,
    items: &[CreditNoteItem],
    decimals: u32,
) -> Result<Vec<TaxLineView>> {
    // Group the first tax by rate, in ten-thousandths of money.
    let mut first_groups: BTreeMap<Dec4, i64> = BTreeMap::new();
    let mut second_taxable: i128 = 0;
    let mut second_first_num: i128 = 0;
    if items.is_empty() {
        let subtotal = note.subtotal.round_to(decimals)?;
        let base = if subtotal.is_zero() && !note.amount.is_zero() {
            note.amount.round_to(decimals)?
        } else {
            subtotal
        };
        first_groups.insert(note.tax_rate, base.raw());
        second_taxable = i128::from(base.raw());
        second_first_num = i128::from(base.raw()) * i128::from(note.tax_rate.raw());
    } else {
        for item in items {
            let taxable = item.total_amount.round_to(decimals)?;
            let rate = item.tax_rate.unwrap_or(note.tax_rate);
            *first_groups.entry(rate).or_insert(0) += taxable.raw();
            if item.tax2_applies {
                second_taxable += i128::from(taxable.raw());
                second_first_num += i128::from(taxable.raw()) * i128::from(rate.raw());
            }
        }
    }
    let first_total = note.tax_amount.sub(note.tax2_amount)?.round_to(decimals)?;
    let mut rows: Vec<(TaxLineView, i128)> = Vec::new();
    for (rate, taxable) in &first_groups {
        let raw_num = i128::from(*taxable) * i128::from(rate.raw());
        let amount = round_ratio(raw_num, 1_000_000, decimals)?;
        rows.push((
            TaxLineView {
                kind: "first".into(),
                rate: *rate,
                compound: false,
                taxable: Dec4::from_raw(*taxable),
                amount,
            },
            raw_num,
        ));
    }
    if !rows.is_empty() {
        let summed = Dec4::sum(rows.iter().map(|(row, _)| row.amount))?;
        let difference = first_total.sub(summed)?;
        if !difference.is_zero() {
            let largest = rows
                .iter()
                .enumerate()
                .max_by_key(|(_, (_, raw))| raw.abs())
                .map(|(i, _)| i)
                .unwrap_or(0);
            rows[largest].0.amount = rows[largest].0.amount.add(difference)?;
        }
    }
    let mut out: Vec<TaxLineView> = rows.into_iter().map(|(row, _)| row).collect();
    let second_amount = note.tax2_amount.round_to(decimals)?;
    if note.tax2_rate.is_some() || !second_amount.is_zero() {
        let compound = note.tax2_compound;
        let base_num = second_taxable * 1_000_000 + if compound { second_first_num } else { 0 };
        let taxable = round_ratio(base_num, 1_000_000, decimals)?;
        out.push(TaxLineView {
            kind: "second".into(),
            rate: note.tax2_rate.unwrap_or(Dec4::ZERO),
            compound,
            taxable,
            amount: second_amount,
        });
    }
    Ok(out)
}
