//! The tax sums of a bill, a quote, a credit note or a repeating bill. No database.
//!
//! Two taxes per bill. Each line has its own first rate (or takes the rate of the bill) and says
//! whether the second tax applies to it. The second tax is simple (on the price) or compound (on the
//! price plus the first tax of the same lines). The bill discount comes before both.
//!
//! Rounding (MONEY.md 1, 4, 5): everything is worked out exactly and rounded once, half up away from
//! zero, to the decimals of the currency: each group of the first tax once, the second tax once. The
//! tax total is the sum of those rows, so a reader can add up the bill by hand.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::{Dec4, Error, Result};

/// A percentage counts ten-thousandths, so `base * rate / RATE_ONE` is the tax.
const RATE_ONE: i128 = 1_000_000;

/// One line as the tax sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The amount of the line, after its own discount, rounded to the currency.
    pub net: Dec4,
    /// `None`: the rate of the bill.
    pub rate: Option<Dec4>,
    pub tax2_applies: bool,
    /// VAT letter of the line (S, Z, AE ...). `None`: the one of the bill.
    pub category: Option<String>,
}

impl Line {
    pub fn new(net: Dec4) -> Line {
        Line {
            net,
            rate: None,
            tax2_applies: true,
            category: None,
        }
    }
}

/// The taxes of the whole bill.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rates {
    pub rate: Dec4,
    /// `None`: no second tax.
    pub tax2_rate: Option<Dec4>,
    pub compound: bool,
    pub category: Option<String>,
}

/// The discount on the whole bill. An amount goes before a percentage, as in the old program.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Discount {
    pub percent: Dec4,
    pub amount: Dec4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    First,
    Second,
}

/// One group of tax: per VAT letter and rate for the first tax, one for the second.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct TaxLine {
    pub kind: Kind,
    /// Empty for the second tax.
    pub category: String,
    pub rate: Dec4,
    pub compound: bool,
    pub taxable: Dec4,
    pub amount: Dec4,
}

/// A printed row: one per kind and rate.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct TaxRow {
    pub kind: Kind,
    pub rate: Dec4,
    pub compound: bool,
    pub amount: Dec4,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Totals {
    /// The lines added up, before the bill discount.
    pub lines_total: Dec4,
    /// What the bill discount takes off.
    pub discount: Dec4,
    /// `lines_total - discount`.
    pub subtotal: Dec4,
    /// Old name `first_tax_amount`: the part of `tax` that is not the second tax.
    pub first_tax: Dec4,
    pub tax2: Dec4,
    /// Both taxes: the sum of the rows.
    pub tax: Dec4,
    pub total: Dec4,
    pub tax_lines: Vec<TaxLine>,
}

fn too_large() -> Error {
    Error::invalid("This number is too large.")
}

fn mul(a: i128, b: i128) -> Result<i128> {
    a.checked_mul(b).ok_or_else(too_large)
}

fn add(a: i128, b: i128) -> Result<i128> {
    a.checked_add(b).ok_or_else(too_large)
}

/// `n / d`, half away from zero.
fn div_round(n: i128, d: i128) -> Result<i128> {
    if d == 0 {
        return Err(Error::invalid("Division by zero."));
    }
    let (q, r) = (n / d, n % d);
    if r.unsigned_abs() >= d.unsigned_abs() - r.unsigned_abs() {
        Ok(q + n.signum() * d.signum())
    } else {
        Ok(q)
    }
}

/// The exact amount `n / d` (in ten-thousandths) rounded once to the decimals of the money.
pub fn round_ratio(n: i128, d: i128, decimals: u32) -> Result<Dec4> {
    let step = 10i128.pow(4 - decimals.min(4));
    let value = mul(div_round(n, mul(d, step)?)?, step)?;
    i64::try_from(value)
        .map(Dec4::from_raw)
        .map_err(|_| too_large())
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i128::try_from(a).unwrap_or(1).max(1)
}

/// The share of every line that is left after the bill discount, as `(numerator, denominator)`.
fn kept(lines_total: i128, discount: Discount) -> (i128, i128) {
    let amount = i128::from(discount.amount.raw());
    let (n, d) = if amount != 0 {
        if lines_total == 0 {
            (1, 1)
        } else {
            (lines_total - amount, lines_total)
        }
    } else {
        (RATE_ONE - i128::from(discount.percent.raw()), RATE_ONE)
    };
    let g = gcd(n, d);
    (n / g, d / g)
}

/// Lines, discount and taxes of a bill, rounded to `decimals` (those of the currency).
pub fn totals(lines: &[Line], rates: &Rates, discount: Discount, decimals: u32) -> Result<Totals> {
    let bill_category = rates.category.as_deref().unwrap_or("S").to_uppercase();
    let mut groups: BTreeMap<(String, Dec4), i128> = BTreeMap::new();
    let (mut sum, mut sum2, mut first2) = (0i128, 0i128, 0i128);
    for line in lines {
        let net = i128::from(line.net.raw());
        let rate = line.rate.unwrap_or(rates.rate);
        let category = match line.category.as_deref() {
            Some(c) if !c.is_empty() => c.to_uppercase(),
            _ => bill_category.clone(),
        };
        let group = groups.entry((category, rate)).or_default();
        *group = add(*group, net)?;
        sum = add(sum, net)?;
        if line.tax2_applies {
            sum2 = add(sum2, net)?;
            first2 = add(first2, mul(net, i128::from(rate.raw()))?)?;
        }
    }

    let (keep, of) = kept(sum, discount);
    let subtotal = if sum == 0 && !discount.amount.is_zero() {
        round_ratio(-i128::from(discount.amount.raw()), 1, decimals)?
    } else {
        round_ratio(mul(sum, keep)?, of, decimals)?
    };
    let lines_total = round_ratio(sum, 1, decimals)?;

    let mut tax_lines = Vec::with_capacity(groups.len() + 1);
    let mut first_tax = Dec4::ZERO;
    for ((category, rate), net) in groups {
        let base = mul(net, keep)?;
        let amount = round_ratio(
            mul(base, i128::from(rate.raw()))?,
            mul(of, RATE_ONE)?,
            decimals,
        )?;
        first_tax = first_tax.add(amount)?;
        tax_lines.push(TaxLine {
            kind: Kind::First,
            category,
            rate,
            compound: false,
            taxable: round_ratio(base, of, decimals)?,
            amount,
        });
    }

    let mut tax2 = Dec4::ZERO;
    if let Some(rate) = rates.tax2_rate {
        // In millionths, so that the first tax of the same lines is added exactly.
        let mut base = mul(sum2, RATE_ONE)?;
        if rates.compound {
            base = add(base, first2)?;
        }
        let base = mul(base, keep)?;
        let of_millionths = mul(of, RATE_ONE)?;
        tax2 = round_ratio(
            mul(base, i128::from(rate.raw()))?,
            mul(of_millionths, RATE_ONE)?,
            decimals,
        )?;
        tax_lines.push(TaxLine {
            kind: Kind::Second,
            category: String::new(),
            rate,
            compound: rates.compound,
            taxable: round_ratio(base, of_millionths, decimals)?,
            amount: tax2,
        });
    }

    let tax = first_tax.add(tax2)?;
    Ok(Totals {
        lines_total,
        discount: lines_total.sub(subtotal)?,
        subtotal,
        first_tax,
        tax2,
        tax,
        total: subtotal.add(tax)?,
        tax_lines,
    })
}

/// The rows as printed: two VAT letters with the same rate are one row. A bill that has no lines yet
/// prints one row of 0 with the rate of the bill.
pub fn printed_rows(lines: &[TaxLine], bill_rate: Dec4) -> Result<Vec<TaxRow>> {
    let mut rows: Vec<TaxRow> = Vec::new();
    if lines.is_empty() {
        rows.push(TaxRow {
            kind: Kind::First,
            rate: bill_rate,
            compound: false,
            amount: Dec4::ZERO,
        });
    }
    for line in lines {
        match rows
            .iter_mut()
            .find(|r| r.kind == line.kind && r.rate == line.rate)
        {
            Some(row) => row.amount = row.amount.add(line.amount)?,
            None => rows.push(TaxRow {
                kind: line.kind,
                rate: line.rate,
                compound: line.compound,
                amount: line.amount,
            }),
        }
    }
    Ok(rows)
}

/// One row of the tax breakdown of an electronic bill (first tax only).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BreakdownRow {
    pub category: String,
    pub rate: Dec4,
    pub taxable: Dec4,
    pub tax: Dec4,
}

pub fn breakdown(lines: &[TaxLine]) -> Vec<BreakdownRow> {
    lines
        .iter()
        .filter(|l| l.kind == Kind::First)
        .map(|l| BreakdownRow {
            category: l.category.clone(),
            rate: l.rate,
            taxable: l.taxable,
            tax: l.amount,
        })
        .collect()
}

/// The single row of a credit note in an electronic bill, as the old CII and FatturaPA writers.
pub fn credit_breakdown(
    category: Option<&str>,
    rate: Dec4,
    taxable: Dec4,
    tax: Dec4,
) -> BreakdownRow {
    let category = match category {
        Some(c) if !c.is_empty() => c.to_owned(),
        _ if rate > Dec4::ZERO => "S".to_owned(),
        _ => "Z".to_owned(),
    };
    BreakdownRow {
        category,
        rate,
        taxable,
        tax,
    }
}

/// A line of an imported Harvest bill.
#[derive(Debug, Clone, Copy)]
pub struct ImportedLine {
    pub amount: Dec4,
    pub taxed: bool,
    pub taxed2: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImportCheck {
    /// The taxes cannot be worked out again from the lines: write the old amounts into the notes.
    pub needs_notes: bool,
    /// The second tax was compound.
    pub compound: bool,
}

/// Whether the taxes of an imported bill come out again, and whether the second one is compound.
pub fn imported_tax_check(
    lines: &[ImportedLine],
    discount_amount: Dec4,
    rates: (Dec4, Dec4),
    amounts: (Dec4, Dec4),
) -> Result<ImportCheck> {
    let discount = Discount {
        percent: Dec4::ZERO,
        amount: discount_amount,
    };
    let work = |compound: bool| -> Result<(Dec4, Dec4)> {
        let lines: Vec<Line> = lines
            .iter()
            .map(|l| Line {
                rate: Some(if l.taxed { rates.0 } else { Dec4::ZERO }),
                tax2_applies: l.taxed2,
                ..Line::new(l.amount)
            })
            .collect();
        let bill = Rates {
            tax2_rate: Some(rates.1),
            compound,
            ..Rates::default()
        };
        let t = totals(&lines, &bill, discount, 2)?;
        Ok((t.first_tax, t.tax2))
    };
    let (first, simple) = work(false)?;
    let (_, compounded) = work(true)?;
    let first_matches = first == amounts.0.round_to(2)?;
    let simple_matches = simple == amounts.1.round_to(2)?;
    let compound_matches = compounded == amounts.1.round_to(2)?;
    let compound = !simple_matches && compound_matches;
    let second_matches = if compound {
        compound_matches
    } else {
        simple_matches
    };
    // Rates that the old program could not keep: more than four decimals cannot reach us, so none.
    Ok(ImportCheck {
        needs_notes: !first_matches || !second_matches,
        compound,
    })
}
