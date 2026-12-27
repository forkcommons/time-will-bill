//! The sums that bills, quotes, credit notes and repeating bills share. No database.
//!
//! - A line: quantity x price, less its discount, rounded once to the currency ([`line_amount`]).
//!   Quantities keep four decimals (MONEY.md 2).
//! - The bill discount and the two taxes: [`twb_taxes::math::totals`], re-exported here.
//! - Hours from time entries into lines: [`group_hours`].
//! - Money received, what is still open and the status of a bill.
//! - What a credit note of a bill holds: [`credit_lines`] and [`credit_totals`].
//!
//! Rounding is half up, away from zero (MONEY.md 1), to the decimals of the currency (MONEY.md 4).

use std::collections::{BTreeMap, HashMap};

use twb_core::{Date, Dec4, Error, Instant, Result};
pub use twb_taxes::math::{Discount, Line, Rates, TaxLine, Totals, round_ratio, totals};

fn too_large() -> Error {
    Error::invalid("This number is too large.")
}

/// A quantity at a price, less a discount. An amount goes before a percentage.
#[derive(Debug, Clone, Copy, Default)]
pub struct Item {
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub discount_percent: Dec4,
    pub discount_amount: Dec4,
}

/// The amount of a line after its discount, rounded once.
pub fn line_amount(item: &Item, decimals: u32) -> Result<Dec4> {
    // In 10^-14 units: quantity x price is 10^-8, a percentage share 10^-6 of that.
    let gross = i128::from(item.quantity.raw())
        .checked_mul(i128::from(item.unit_price.raw()))
        .ok_or_else(too_large)?;
    let amount = i128::from(item.discount_amount.raw());
    let exact = if amount != 0 {
        gross
            .checked_sub(amount * 10_000)
            .and_then(|v| v.checked_mul(1_000_000))
    } else {
        gross.checked_mul(1_000_000 - i128::from(item.discount_percent.raw()))
    }
    .ok_or_else(too_large)?;
    round_ratio(exact, 10_000 * 1_000_000, decimals)
}

/// Quantity x price before the discount, rounded once.
pub fn gross_amount(item: &Item, decimals: u32) -> Result<Dec4> {
    item.quantity.mul_round(item.unit_price, decimals)
}

// ---------------------------------------------------------------------------------------------
// Hours
// ---------------------------------------------------------------------------------------------

/// The hours of a time entry before the rounding of a line: four decimals, so that a few seconds
/// are still more than nothing.
pub fn hours_of_seconds(seconds: i64) -> Result<Dec4> {
    round_ratio(i128::from(seconds) * i128::from(Dec4::SCALE), 3600, 4)
}

/// Which entries share a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One line per entry.
    Detailed,
    Task,
    Person,
    TaskPerson,
    Project,
    /// No hours on the bill.
    None,
}

impl Layout {
    pub const ALL: [Layout; 6] = [
        Layout::Detailed,
        Layout::Task,
        Layout::Person,
        Layout::TaskPerson,
        Layout::Project,
        Layout::None,
    ];

    /// The name in the database and the API.
    pub fn name(self) -> &'static str {
        match self {
            Layout::Detailed => "detailed",
            Layout::Task => "task",
            Layout::Person => "person",
            Layout::TaskPerson => "task_person",
            Layout::Project => "project",
            Layout::None => "none",
        }
    }

    pub fn parse(text: &str) -> Option<Layout> {
        let text = text.trim().to_lowercase();
        Layout::ALL.into_iter().find(|l| l.name() == text)
    }

    /// The layout of the two older switches `group` and `group_by_task`.
    pub fn from_switches(group: Option<bool>, group_by_task: Option<bool>) -> Layout {
        match (group, group_by_task) {
            (Some(false), _) => Layout::Detailed,
            (_, Some(false)) => Layout::Project,
            _ => Layout::Task,
        }
    }
}

/// An id with its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub id: i64,
    pub name: String,
}

/// A billable time entry.
#[derive(Debug, Clone)]
pub struct Entry {
    pub id: i64,
    /// What is billed of it, without the part that prepaid hours cover, not yet rounded to the two
    /// decimals of a line. See [`hours_of_seconds`].
    pub hours: Dec4,
    /// The hourly price of this entry, rounded to cents; 0 when nobody has one.
    pub rate: Dec4,
    pub task: Option<Named>,
    pub person: Named,
    pub project: Option<Named>,
    pub start: Option<Instant>,
}

/// A line made of hours.
#[derive(Debug, Clone, PartialEq)]
pub struct HoursLine {
    pub quantity: Dec4,
    pub unit_price: Dec4,
    /// Oldest first.
    pub entry_ids: Vec<i64>,
    /// The group had several rates: the description of each line says its rate.
    pub split_by_rate: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hours {
    pub lines: Vec<HoursLine>,
    /// Entries too short for a line (0.00 h once rounded): they stay unbilled (MONEY.md 7).
    pub left_out: Vec<i64>,
}

/// Entries without a start stand last.
fn order(e: &Entry) -> (bool, Option<Instant>, i64) {
    (e.start.is_none(), e.start, e.id)
}

/// Sorts by name without case; a missing name stands last.
fn name_key(name: Option<&Named>) -> (bool, String) {
    (
        name.is_none(),
        name.map(|n| n.name.to_lowercase()).unwrap_or_default(),
    )
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Task {
    Some(i64),
    NoneIn(Option<i64>),
}

type GroupKey = (Option<i64>, Option<Task>, Option<i64>);

fn group_key(layout: Layout, e: &Entry) -> GroupKey {
    let project = e.project.as_ref().map(|p| p.id);
    let task = || match &e.task {
        Some(t) => Task::Some(t.id),
        None => Task::NoneIn(project),
    };
    match layout {
        Layout::Detailed => (Some(e.id), None, None),
        Layout::Person => (None, None, Some(e.person.id)),
        Layout::TaskPerson => (None, Some(task()), Some(e.person.id)),
        Layout::Project => (project, None, None),
        Layout::Task | Layout::None => (None, Some(task()), None),
    }
}

/// Puts entries into lines. Inside a group of the layout, entries with different rates get their own
/// line, so quantity x price is always the amount of the line. Each entry's hours are rounded to two
/// decimals, half up (MONEY.md 1), before they are added, so the hours are the same in every layout.
pub fn group_hours(layout: Layout, entries: &[Entry]) -> Result<Hours> {
    let mut out = Hours::default();
    if layout == Layout::None {
        return Ok(out);
    }
    let mut entries: Vec<&Entry> = entries.iter().filter(|e| e.hours > Dec4::ZERO).collect();
    entries.sort_by_key(|e| order(e));
    let mut groups: BTreeMap<GroupKey, Vec<&Entry>> = BTreeMap::new();
    for e in entries {
        if e.hours.round_to(2)?.is_zero() {
            out.left_out.push(e.id);
            continue;
        }
        groups.entry(group_key(layout, e)).or_default().push(e);
    }
    let mut groups: Vec<Vec<&Entry>> = groups.into_values().collect();
    groups.sort_by_key(|group| {
        let first = group[0];
        let task = name_key(first.task.as_ref());
        let person = name_key(Some(&first.person));
        let names = match layout {
            Layout::Task => (Some(task), None),
            Layout::Person => (None, Some(person)),
            Layout::TaskPerson => (Some(task), Some(person)),
            Layout::Project => (Some(name_key(first.project.as_ref())), None),
            Layout::Detailed | Layout::None => (None, None),
        };
        (names, order(first))
    });
    for group in groups {
        // Rates in the order of their first entry, then of the rate.
        let mut rates: Vec<(Dec4, Vec<&Entry>)> = Vec::new();
        for e in group {
            match rates.iter_mut().find(|(rate, _)| *rate == e.rate) {
                Some((_, list)) => list.push(e),
                None => rates.push((e.rate, vec![e])),
            }
        }
        rates.sort_by_key(|(rate, list)| (order(list[0]), *rate));
        let split = rates.len() > 1;
        for (rate, list) in rates {
            let mut quantity = Dec4::ZERO;
            for e in &list {
                quantity = quantity.add(e.hours.round_to(2)?)?;
            }
            out.lines.push(HoursLine {
                quantity,
                unit_price: rate,
                entry_ids: list.iter().map(|e| e.id).collect(),
                split_by_rate: split,
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Money received and status
// ---------------------------------------------------------------------------------------------

/// `invoices.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Draft,
    Issued,
    Sent,
    Paid,
    Overdue,
    Cancelled,
    WrittenOff,
}

impl Status {
    pub const ALL: [Status; 7] = [
        Status::Draft,
        Status::Issued,
        Status::Sent,
        Status::Paid,
        Status::Overdue,
        Status::Cancelled,
        Status::WrittenOff,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Issued => "issued",
            Status::Sent => "sent",
            Status::Paid => "paid",
            Status::Overdue => "overdue",
            Status::Cancelled => "cancelled",
            Status::WrittenOff => "written_off",
        }
    }

    /// `void` is the old word for cancelled.
    pub fn parse(text: &str) -> Option<Status> {
        if text == "void" {
            return Some(Status::Cancelled);
        }
        Status::ALL.into_iter().find(|s| s.name() == text)
    }

    /// Left draft and still counts: the lines are locked and the time entries are billed.
    pub fn is_issued(self) -> bool {
        matches!(
            self,
            Status::Issued | Status::Sent | Status::Overdue | Status::Paid | Status::WrittenOff
        )
    }

    /// Whether a person may change the status from `self` to `next`. Cancelling a bill with
    /// payments is refused by [`may_cancel`].
    pub fn may_become(self, next: Status) -> bool {
        use Status::*;
        if self == next {
            return true;
        }
        match self {
            Draft => matches!(next, Issued | Sent | Cancelled),
            Issued => matches!(next, Sent | Cancelled | WrittenOff),
            Sent => matches!(next, Paid | Overdue | Cancelled | WrittenOff),
            Overdue => matches!(next, Paid | Cancelled | WrittenOff),
            WrittenOff => next == Paid,
            Paid | Cancelled => false,
        }
    }
}

/// A bill on which money was received cannot be cancelled: it gets a credit note.
pub fn may_cancel(status: Status, amount_paid: Dec4, has_completed_payment: bool) -> bool {
    status.may_become(Status::Cancelled) && amount_paid <= Dec4::ZERO && !has_completed_payment
}

/// `invoices.payment_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentStatus {
    Unpaid,
    PartiallyPaid,
    FullyPaid,
    Overpaid,
}

impl PaymentStatus {
    pub fn name(self) -> &'static str {
        match self {
            PaymentStatus::Unpaid => "unpaid",
            PaymentStatus::PartiallyPaid => "partially_paid",
            PaymentStatus::FullyPaid => "fully_paid",
            PaymentStatus::Overpaid => "overpaid",
        }
    }

    pub fn is_settled(self) -> bool {
        matches!(self, PaymentStatus::FullyPaid | PaymentStatus::Overpaid)
    }

    pub fn of(amount_paid: Dec4, total: Dec4) -> PaymentStatus {
        if amount_paid.is_zero() {
            PaymentStatus::Unpaid
        } else if amount_paid > total {
            PaymentStatus::Overpaid
        } else if amount_paid == total {
            PaymentStatus::FullyPaid
        } else {
            PaymentStatus::PartiallyPaid
        }
    }
}

/// The status after the money received changed. A settled bill is paid (also a draft); a paid bill
/// that is no longer settled is sent again. A cancelled bill stays cancelled.
pub fn status_after_payment(status: Status, payment: PaymentStatus) -> Status {
    match status {
        Status::Cancelled => status,
        _ if payment.is_settled() => Status::Paid,
        Status::Paid => Status::Sent,
        _ => status,
    }
}

/// Still open: total and late fees, less money received, less credit notes (every credit note of
/// the bill, also a draft one, as the old program).
pub fn open_amount(total: Dec4, late_fee: Dec4, paid: Dec4, credited: Dec4) -> Result<Dec4> {
    total.add(late_fee)?.sub(paid)?.sub(credited)
}

/// What counts as money owed: nothing for a written off or cancelled bill. Money paid over the
/// bill is not a negative amount to pay (see [`overpaid`]). A minus bill (the office owes the
/// client) stays negative.
pub fn owed(status: Status, open: Dec4, paid: Dec4) -> Dec4 {
    match status {
        Status::Cancelled | Status::WrittenOff => Dec4::ZERO,
        _ => open.add(overpaid(status, open, paid)).unwrap_or(open),
    }
}

/// The part of the payments that is more than the bill (zero on a cancelled or written off bill).
pub fn overpaid(status: Status, open: Dec4, paid: Dec4) -> Dec4 {
    match status {
        Status::Cancelled | Status::WrittenOff => Dec4::ZERO,
        _ if open.is_negative() && paid > Dec4::ZERO => open.neg().unwrap_or(Dec4::ZERO).min(paid),
        _ => Dec4::ZERO,
    }
}

pub fn is_overdue(status: Status, due: Date, today: Date) -> bool {
    matches!(status, Status::Sent | Status::Issued | Status::Overdue) && today > due
}

pub fn days_overdue(status: Status, due: Date, today: Date) -> i64 {
    if is_overdue(status, due, today) {
        today.days_since(due)
    } else {
        0
    }
}

/// The word a list shows for a bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Draft,
    Issued,
    Sent,
    PartPaid,
    Paid,
    Overdue,
    WrittenOff,
    Cancelled,
}

pub fn shown(status: Status, payment: PaymentStatus, due: Date, today: Date) -> Shown {
    match status {
        Status::Draft => Shown::Draft,
        Status::Cancelled => Shown::Cancelled,
        Status::WrittenOff => Shown::WrittenOff,
        Status::Paid => Shown::Paid,
        _ if status == Status::Overdue || is_overdue(status, due, today) => Shown::Overdue,
        _ if payment == PaymentStatus::PartiallyPaid => Shown::PartPaid,
        Status::Issued => Shown::Issued,
        _ => Shown::Sent,
    }
}

// ---------------------------------------------------------------------------------------------
// Credit notes against a bill
// ---------------------------------------------------------------------------------------------

/// Something a bill charges, in print order: its lines, then goods and expenses.
#[derive(Debug, Clone)]
pub struct Billed {
    /// The bill line; `None` for goods and expenses, which a partial credit cannot pick.
    pub item_id: Option<i64>,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    /// The amount of the line after its own discount.
    pub line: Line,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreditLine {
    pub item_id: Option<i64>,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    /// The share of line discount and bill discount of this quantity.
    pub discount_amount: Dec4,
    pub line: Line,
}

/// The lines of a credit note: the whole bill (`wanted` is `None`), or only the given bill lines
/// with the quantity to credit (`None`: all of the line). Each carries its share of the discounts.
pub fn credit_lines(
    billed: &[Billed],
    discount: Discount,
    bill_subtotal: Dec4,
    wanted: Option<&HashMap<i64, Option<Dec4>>>,
    decimals: u32,
) -> Result<Vec<CreditLine>> {
    let combined = Dec4::sum(billed.iter().map(|b| b.line.net))?;
    let sum = i128::from(combined.raw());
    // What the bill discount leaves of every line: keep / of.
    let (keep, of) = if sum == 0 {
        (1, 1)
    } else if !discount.amount.is_zero() {
        (sum - i128::from(discount.amount.raw()), sum)
    } else {
        (1_000_000 - i128::from(discount.percent.raw()), 1_000_000)
    };

    let mut out: Vec<CreditLine> = Vec::new();
    // Exact size of each share, to find the largest line.
    let mut sizes: Vec<i128> = Vec::new();
    for b in billed {
        let mut quantity = b.quantity;
        let (mut part, mut whole) = (1i128, 1i128);
        if let Some(wanted) = wanted {
            let Some(asked) = b.item_id.and_then(|id| wanted.get(&id)) else {
                continue;
            };
            if !b.quantity.is_zero() {
                let asked = asked.filter(|q| !q.is_zero()).unwrap_or(b.quantity);
                (part, whole) = (i128::from(asked.raw()), i128::from(b.quantity.raw()));
                quantity = asked;
            }
        }
        let n = i128::from(b.line.net.raw())
            .checked_mul(keep)
            .and_then(|v| v.checked_mul(part))
            .ok_or_else(too_large)?;
        let d = of.checked_mul(whole).ok_or_else(too_large)?;
        let net = round_ratio(n, d, decimals)?;
        sizes.push((n / d).abs());
        out.push(CreditLine {
            item_id: b.item_id,
            quantity,
            unit_price: b.unit_price,
            discount_amount: Dec4::ZERO,
            line: Line {
                net,
                ..b.line.clone()
            },
        });
    }

    if wanted.is_none() && !out.is_empty() {
        // The lines add up to the bill: the largest line takes the odd cent.
        let mut target = round_ratio(sum.checked_mul(keep).ok_or_else(too_large)?, of, decimals)?;
        let cent = Dec4::from_raw(10i64.pow(4 - decimals.min(4)));
        let stored = bill_subtotal.round_to(decimals)?;
        if stored.sub(target)?.raw().abs() <= cent.raw() {
            target = stored;
        }
        let largest = (0..out.len()).rev().max_by_key(|i| sizes[*i]).unwrap_or(0);
        let rest = target.sub(Dec4::sum(out.iter().map(|c| c.line.net))?)?;
        out[largest].line.net = out[largest].line.net.add(rest)?;
    }
    for credit in &mut out {
        credit.discount_amount = credit
            .quantity
            .mul_round(credit.unit_price, decimals)?
            .sub(credit.line.net)?;
    }
    Ok(out)
}

/// The one line of a free amount credit: the amount, with no tax on it.
pub fn amount_credit_line(amount: Dec4) -> CreditLine {
    CreditLine {
        item_id: None,
        quantity: Dec4::from_raw(Dec4::SCALE),
        unit_price: amount,
        discount_amount: Dec4::ZERO,
        line: Line {
            rate: Some(Dec4::ZERO),
            ..Line::new(amount)
        },
    }
}

/// Sums of a credit note. A credit of the whole bill has exactly the sums of the bill.
pub fn credit_totals(
    lines: &[CreditLine],
    rates: &Rates,
    full_credit_of: Option<&Totals>,
    decimals: u32,
) -> Result<Totals> {
    let plain: Vec<Line> = lines
        .iter()
        .map(|c| Line {
            category: None,
            ..c.line.clone()
        })
        .collect();
    let rates = Rates {
        category: None,
        ..rates.clone()
    };
    let t = totals(&plain, &rates, Discount::default(), decimals)?;
    match full_credit_of {
        Some(bill) if bill.subtotal == t.subtotal => Ok(bill.clone()),
        _ => Ok(t),
    }
}

/// The rules of bill math that the old results do not reach.
#[cfg(test)]
mod rule_tests {
    use std::collections::HashMap;

    use super::*;
    use twb_core::{Date, Dec4, Instant};

    fn d(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn a_line_is_rounded_once_and_an_amount_off_goes_before_a_percentage() {
        let item = Item {
            quantity: d("1.005"),
            unit_price: d("10"),
            discount_percent: d("50"),
            discount_amount: d("0.005"),
        };
        assert_eq!(line_amount(&item, 2).unwrap(), d("10.05"));
        assert_eq!(gross_amount(&item, 2).unwrap(), d("10.05"));
        let percent = Item {
            discount_amount: Dec4::ZERO,
            ..item
        };
        assert_eq!(line_amount(&percent, 2).unwrap(), d("5.03"));
        let minus = Item {
            quantity: d("-1"),
            unit_price: d("2.345"),
            ..Item::default()
        };
        assert_eq!(line_amount(&minus, 2).unwrap(), d("-2.35"));
        let huge = Item {
            quantity: Dec4::MAX,
            unit_price: Dec4::MAX,
            ..Item::default()
        };
        assert!(line_amount(&huge, 2).is_err());
    }

    #[test]
    fn hours_round_half_up_on_a_line_and_very_short_entries_are_left_out() {
        let of = |seconds| hours_of_seconds(seconds).unwrap();
        assert_eq!(
            [of(5400), of(450), of(18), of(14)],
            [d("1.5"), d("0.125"), d("0.005"), d("0.0039")]
        );
        let entries: Vec<Entry> = [450, 449, 18, 17, 0]
            .into_iter()
            .enumerate()
            .map(|(i, seconds)| Entry {
                hours: of(seconds),
                ..entry(i as i64 + 1, "0", "100", Some("writing"), "Bo", 9)
            })
            .collect();
        let hours = group_hours(Layout::Task, &entries).unwrap();
        // 0.13 + 0.12 + 0.01; 17 s is 0.00 h; an entry with nothing left to bill is not named.
        assert_eq!(hours.lines[0].quantity, d("0.26"));
        assert_eq!(hours.lines[0].entry_ids, [1, 2, 3]);
        assert_eq!(hours.left_out, [4]);
    }

    fn entry(
        id: i64,
        hours: &str,
        rate: &str,
        task: Option<&str>,
        person: &str,
        hour: u32,
    ) -> Entry {
        Entry {
            id,
            hours: d(hours),
            rate: d(rate),
            task: task.map(|name| Named {
                id: i64::from(name.as_bytes()[0]),
                name: name.into(),
            }),
            person: Named {
                id: i64::from(person.as_bytes()[0]),
                name: person.into(),
            },
            project: Some(Named {
                id: 1,
                name: "Lease".into(),
            }),
            start: Some(Instant::parse(&format!("2026-03-02T{hour:02}:00:00Z")).unwrap()),
        }
    }

    #[test]
    fn entries_are_grouped_by_layout_and_split_by_rate() {
        let entries = [
            entry(1, "1", "100", Some("writing"), "Bo", 9),
            entry(2, "2", "80", Some("Calls"), "Ann", 10),
            entry(3, "0.5", "100", Some("Calls"), "Bo", 11),
            entry(4, "0", "100", Some("Calls"), "Bo", 12),
        ];
        let ids = |layout| -> Vec<Vec<i64>> {
            group_hours(layout, &entries)
                .unwrap()
                .lines
                .into_iter()
                .map(|l| l.entry_ids)
                .collect()
        };
        assert_eq!(ids(Layout::Detailed), [vec![1], vec![2], vec![3]]);
        // Names without case; the two rates of "Calls" make two lines.
        assert_eq!(ids(Layout::Task), [vec![2], vec![3], vec![1]]);
        assert_eq!(ids(Layout::Person), [vec![2], vec![1, 3]]);
        assert_eq!(ids(Layout::TaskPerson), [vec![2], vec![3], vec![1]]);
        assert_eq!(ids(Layout::Project), [vec![1, 3], vec![2]]);
        assert!(ids(Layout::None).is_empty());
        let task = group_hours(Layout::Task, &entries).unwrap();
        assert_eq!(
            task.lines
                .iter()
                .map(|l| l.split_by_rate)
                .collect::<Vec<_>>(),
            [true, true, false]
        );
    }

    #[test]
    fn the_layout_has_its_old_names_and_switches() {
        for layout in Layout::ALL {
            assert_eq!(
                Layout::parse(&format!(" {} ", layout.name().to_uppercase())),
                Some(layout)
            );
        }
        assert_eq!(Layout::parse("weekly"), None);
        assert_eq!(
            Layout::from_switches(Some(false), Some(true)),
            Layout::Detailed
        );
        assert_eq!(Layout::from_switches(None, Some(false)), Layout::Project);
        assert_eq!(Layout::from_switches(None, None), Layout::Task);
    }

    #[test]
    fn a_status_changes_only_along_the_allowed_ways() {
        use Status::*;
        let allowed = [
            (Draft, vec![Issued, Sent, Cancelled]),
            (Issued, vec![Sent, Cancelled, WrittenOff]),
            (Sent, vec![Paid, Overdue, Cancelled, WrittenOff]),
            (Overdue, vec![Paid, Cancelled, WrittenOff]),
            (WrittenOff, vec![Paid]),
            (Paid, vec![]),
            (Cancelled, vec![]),
        ];
        for (from, to) in allowed {
            for next in Status::ALL {
                assert_eq!(
                    from.may_become(next),
                    next == from || to.contains(&next),
                    "{from:?} {next:?}"
                );
            }
        }
        assert_eq!(Status::parse("void"), Some(Cancelled));
        for status in Status::ALL {
            assert_eq!(Status::parse(status.name()), Some(status));
        }
        assert!(!Draft.is_issued() && !Cancelled.is_issued() && Paid.is_issued());
        assert!(may_cancel(Sent, Dec4::ZERO, false));
        assert!(!may_cancel(Sent, d("1"), false) && !may_cancel(Sent, Dec4::ZERO, true));
        assert!(!may_cancel(Paid, Dec4::ZERO, false));
    }

    #[test]
    fn money_received_sets_paid_and_taking_it_back_sets_sent() {
        let total = d("100");
        let of = |paid: &str| PaymentStatus::of(d(paid), total).name();
        assert_eq!(
            [of("0"), of("99.99"), of("100"), of("100.01")],
            ["unpaid", "partially_paid", "fully_paid", "overpaid"]
        );
        assert_eq!(
            PaymentStatus::of(Dec4::ZERO, Dec4::ZERO),
            PaymentStatus::Unpaid
        );
        use Status::*;
        for from in [Draft, Sent, Overdue, WrittenOff, Paid] {
            assert_eq!(status_after_payment(from, PaymentStatus::Overpaid), Paid);
        }
        assert_eq!(
            status_after_payment(Paid, PaymentStatus::PartiallyPaid),
            Sent
        );
        assert_eq!(
            status_after_payment(Overdue, PaymentStatus::PartiallyPaid),
            Overdue
        );
        assert_eq!(
            status_after_payment(Cancelled, PaymentStatus::FullyPaid),
            Cancelled
        );
    }

    #[test]
    fn a_bill_is_overdue_the_day_after_it_was_due() {
        let due = day("2026-03-04");
        assert!(!is_overdue(Status::Sent, due, due));
        assert_eq!(days_overdue(Status::Sent, due, day("2026-03-07")), 3);
        assert_eq!(days_overdue(Status::Draft, due, day("2026-03-07")), 0);
    }

    #[test]
    fn a_list_shows_part_paid_overdue_and_written_off() {
        let due = day("2026-03-04");
        let (before, after) = (day("2026-03-01"), day("2026-03-05"));
        let part = PaymentStatus::PartiallyPaid;
        let none = PaymentStatus::Unpaid;
        assert_eq!(shown(Status::Sent, part, due, before), Shown::PartPaid);
        assert_eq!(shown(Status::Sent, part, due, after), Shown::Overdue);
        assert_eq!(shown(Status::Sent, none, due, before), Shown::Sent);
        assert_eq!(shown(Status::Issued, none, due, before), Shown::Issued);
        assert_eq!(shown(Status::Overdue, none, due, before), Shown::Overdue);
        assert_eq!(shown(Status::Draft, part, due, after), Shown::Draft);
        assert_eq!(shown(Status::Paid, none, due, after), Shown::Paid);
        assert_eq!(
            shown(Status::WrittenOff, part, due, after),
            Shown::WrittenOff
        );
        assert_eq!(shown(Status::Cancelled, none, due, after), Shown::Cancelled);
    }

    #[test]
    fn a_written_off_or_cancelled_bill_is_not_money_owed() {
        let open = open_amount(d("121"), d("5"), d("50"), d("10")).unwrap();
        assert_eq!(open, d("66"));
        assert_eq!(owed(Status::Overdue, open, Dec4::ZERO), d("66"));
        assert_eq!(owed(Status::WrittenOff, open, Dec4::ZERO), Dec4::ZERO);
        assert_eq!(owed(Status::Cancelled, open, Dec4::ZERO), Dec4::ZERO);
    }

    #[test]
    fn a_partial_credit_takes_its_share_of_both_discounts() {
        let line = |id, quantity: &str, net: &str| Billed {
            item_id: Some(id),
            quantity: d(quantity),
            unit_price: d("100"),
            line: Line::new(d(net)),
        };
        let goods = Billed {
            item_id: None,
            ..line(9, "1", "10")
        };
        // 10 % line discount on the first line, 10 % on the bill.
        let billed = [line(1, "2", "180"), line(2, "1", "100"), goods];
        let discount = Discount {
            percent: d("10"),
            amount: Dec4::ZERO,
        };
        let wanted = HashMap::from([(1, Some(d("1"))), (2, None)]);
        let lines = credit_lines(&billed, discount, d("261"), Some(&wanted), 2).unwrap();
        let got: Vec<_> = lines
            .iter()
            .map(|l| (l.quantity, l.line.net, l.discount_amount))
            .collect();
        assert_eq!(
            got,
            [(d("1"), d("81"), d("19")), (d("1"), d("90"), d("10"))]
        );
    }

    #[test]
    fn the_largest_line_of_a_full_credit_takes_the_odd_cent() {
        let line = |id, net: &str| Billed {
            item_id: Some(id),
            quantity: d("1"),
            unit_price: d(net),
            line: Line::new(d(net)),
        };
        let billed = [line(1, "0.05"), line(2, "0.05"), line(3, "0.05")];
        let discount = Discount {
            percent: d("10"),
            amount: Dec4::ZERO,
        };
        // Each share is 0.045, rounded 0.05; the bill says 0.14.
        let lines = credit_lines(&billed, discount, d("0.14"), None, 2).unwrap();
        let sum = Dec4::sum(lines.iter().map(|l| l.line.net)).unwrap();
        assert_eq!(sum, d("0.14"));
    }
}

/// The bill sums against every bill the old program made (tools/compare: scenarios and results/old).
/// Where MONEY.md says the old program was wrong, the new value is written here, with the rule.
#[cfg(test)]
mod old_result_tests {
    use std::collections::{BTreeSet, HashMap};
    use std::path::PathBuf;

    use super::*;
    use twb_core::serde_json::{Value, from_str};
    use twb_core::{Dec4, Instant, currency_decimals};

    fn compare_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tools/compare")
    }

    fn scenarios() -> Vec<(String, Value, Value)> {
        let dir = compare_dir();
        let mut names: Vec<String> = std::fs::read_dir(dir.join("results/old"))
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert!(names.len() >= 46, "a scenario is gone: {}", names.len());
        names
            .into_iter()
            .map(|file| {
                let load = |folder: &str| -> Value {
                    from_str(&std::fs::read_to_string(dir.join(folder).join(&file)).unwrap())
                        .unwrap()
                };
                let name = file.trim_end_matches(".json").to_owned();
                (name, load("scenarios"), load("results/old"))
            })
            .collect()
    }

    fn d(value: &Value) -> Dec4 {
        Dec4::parse(value.as_str().unwrap()).unwrap()
    }

    fn opt(value: &Value) -> Option<Dec4> {
        value.as_str().map(|t| Dec4::parse(t).unwrap())
    }

    fn list(value: &Value) -> &[Value] {
        value.as_array().map(Vec::as_slice).unwrap_or_default()
    }

    fn text(value: &Value) -> &str {
        value.as_str().unwrap_or_default()
    }

    /// Differences that are meant, as `scenario bill what: old -> new`, each under its rule; the test fails on any other difference and on a listed one that no longer happens.
    const CHANGED: &[&str] = &[
        // MONEY.md 2: no way through float. 1.005, 2.675, 0.015 and 3 x 0.335 round half up.
        "rounding_half_cents b1 line 1: 1 -> 1.01",
        "rounding_half_cents b1 line 2: 2.67 -> 2.68",
        "rounding_half_cents b1 line 3: 0.01 -> 0.02",
        "rounding_half_cents b1 line 6: 1 -> 1.01",
        "rounding_half_cents b1 subtotal: 19.13 -> 19.2",
        "rounding_half_cents b1 tax: 4.02 -> 4.03",
        "rounding_half_cents b1 total: 23.15 -> 23.23",
        "rounding_half_cents b1 open: 23.15 -> 23.23",
        "currency_decimals b_eur line 0: 10.55 -> 10.56",
        "currency_decimals b_eur subtotal: 10.55 -> 10.56",
        "currency_decimals b_eur total: 12.77 -> 12.78",
        "currency_decimals b_eur open: 12.77 -> 12.78",
        // MONEY.md 4: yen have no decimals, dinars have three.
        "currency_decimals b_jpy line 0: 1000.55 -> 1001",
        "currency_decimals b_jpy subtotal: 1000.55 -> 1001",
        "currency_decimals b_jpy tax: 100.06 -> 100",
        "currency_decimals b_jpy total: 1100.61 -> 1101",
        "currency_decimals b_jpy open: 1100.61 -> 1101",
        "currency_decimals b_client_cur line 0: 500.5 -> 501",
        "currency_decimals b_client_cur subtotal: 500.5 -> 501",
        "currency_decimals b_client_cur tax: 50.05 -> 50",
        "currency_decimals b_client_cur total: 550.55 -> 551",
        "currency_decimals b_client_cur open: 550.55 -> 551",
        "currency_decimals b_bhd line 0: 10.55 -> 10.555",
        "currency_decimals b_bhd subtotal: 10.55 -> 10.555",
        "currency_decimals b_bhd tax: 1.06 -> 1.056",
        "currency_decimals b_bhd total: 11.61 -> 11.611",
        "currency_decimals b_bhd open: 11.61 -> 11.611",
        // MONEY.md 5: the tax total is the sum of the printed rows.
        "discount_invoice_percent b1 tax: 82.66 -> 82.67",
        "discount_invoice_percent b1 total: 592.66 -> 592.67",
        "discount_invoice_percent b1 open: 592.66 -> 592.67",
        "tax_line_rates_mixed b1 tax: 30.03 -> 30.04",
        "tax_line_rates_mixed b1 total: 330.18 -> 330.19",
        "tax_line_rates_mixed b1 open: 330.18 -> 330.19",
    ];

    struct Diffs(BTreeSet<String>);

    impl Diffs {
        fn check(&mut self, at: &str, what: &str, old: Dec4, new: Dec4) {
            if old != new {
                self.0.insert(format!("{at} {what}: {old} -> {new}"));
            }
        }

        fn same(&mut self, at: &str, what: &str, old: &str, new: &str) {
            if old != new {
                self.0.insert(format!("{at} {what}: {old} -> {new}"));
            }
        }
    }

    fn discount_of(bill: &Value) -> Discount {
        Discount {
            percent: d(&bill["discount_percent"]),
            amount: d(&bill["discount_amount"]),
        }
    }

    fn rates_of(bill: &Value) -> Rates {
        Rates {
            rate: d(&bill["tax_rate"]),
            tax2_rate: opt(&bill["tax2_rate"]),
            compound: bill["tax2_compound"].as_bool().unwrap(),
            category: None,
        }
    }

    fn item_of(line: &Value) -> Item {
        Item {
            quantity: d(&line["quantity"]),
            unit_price: d(&line["unit_price"]),
            discount_percent: d(&line["discount_percent"]),
            discount_amount: d(&line["discount_amount"]),
        }
    }

    /// Everything the bill charges: its lines (amounts worked out again), then the billed expenses.
    /// A typed line is worked out from what was typed (`spec`), because the old program kept only two
    /// decimals of it.
    fn billed(
        bill: &Value,
        spec: Option<&Value>,
        decimals: u32,
        at: &str,
        diffs: &mut Diffs,
    ) -> Vec<Billed> {
        let typed = spec.map(|s| list(&s["lines"])).unwrap_or_default();
        let mut next_typed = typed.iter();
        let mut out: Vec<Billed> = list(&bill["lines"])
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut item = item_of(l);
                if l["kind"] == "manual"
                    && let Some(t) = next_typed.next()
                {
                    item.quantity = d(&t["quantity"]);
                    item.unit_price = d(&t["unit_price"]);
                }
                let net = line_amount(&item, decimals).unwrap();
                diffs.check(at, &format!("line {i}"), d(&l["total_amount"]), net);
                Billed {
                    item_id: Some(i as i64),
                    quantity: item.quantity,
                    unit_price: item.unit_price,
                    line: Line {
                        net,
                        rate: opt(&l["tax_rate"]),
                        tax2_applies: l["tax2_applies"].as_bool().unwrap(),
                        category: l["vat_category"].as_str().map(str::to_owned),
                    },
                }
            })
            .collect();
        for e in list(&bill["expenses"]) {
            let amount = d(&e["total_amount"]);
            out.push(Billed {
                item_id: None,
                quantity: Dec4::from_raw(Dec4::SCALE),
                unit_price: amount,
                line: Line::new(amount.round_to(decimals).unwrap()),
            });
        }
        out
    }

    #[test]
    fn every_old_bill_adds_up_the_same() {
        let mut diffs = Diffs(BTreeSet::new());
        let (mut bills, mut credits) = (0, 0);
        for (name, scenario, result) in scenarios() {
            for bill in list(&result["bills"]) {
                bills += 1;
                let key = text(&bill["key"]);
                let at = format!("{name} {key}");
                let spec = list(&scenario["bills"])
                    .iter()
                    .find(|b| b["key"] == bill["key"]);
                let decimals = currency_decimals(text(&bill["currency"]));
                let mut items = billed(bill, spec, decimals, &at, &mut diffs);
                // A bill cancelled without a credit note gave its expenses back as well.
                if bill["status"] == "cancelled" && list(&bill["credits"]).is_empty() {
                    for title in spec.map(|s| list(&s["expenses"])).unwrap_or_default() {
                        for x in list(&scenario["expenses"])
                            .iter()
                            .filter(|x| x["title"] == *title)
                        {
                            let tax = opt(&x["tax_amount"]).unwrap_or(Dec4::ZERO);
                            items.push(Billed {
                                item_id: None,
                                quantity: Dec4::from_raw(Dec4::SCALE),
                                unit_price: d(&x["amount"]),
                                line: Line::new(d(&x["amount"]).add(tax).unwrap()),
                            });
                        }
                    }
                }
                // Cancelling gave the expenses back, so the old result no longer lists them on the
                // bill; its full credit note still does.
                for c in list(&bill["credits"]) {
                    if bill["status"] == "cancelled" {
                        for was in list(&c["lines"]).iter().skip(items.len()) {
                            items.push(Billed {
                                item_id: None,
                                quantity: d(&was["quantity"]),
                                unit_price: d(&was["unit_price"]),
                                line: Line::new(d(&was["total_amount"])),
                            });
                        }
                    }
                }
                let lines: Vec<Line> = items.iter().map(|b| b.line.clone()).collect();
                let sums = totals(&lines, &rates_of(bill), discount_of(bill), decimals).unwrap();
                diffs.check(&at, "subtotal", d(&bill["subtotal"]), sums.subtotal);
                diffs.check(&at, "tax", d(&bill["tax_amount"]), sums.tax);
                diffs.check(&at, "tax2", d(&bill["tax2_amount"]), sums.tax2);
                diffs.check(&at, "total", d(&bill["total_amount"]), sums.total);

                // Money received and what is open, from the new total.
                let paid = Dec4::sum(
                    list(&bill["payments"])
                        .iter()
                        .filter(|p| p["status"] == "completed")
                        .map(|p| d(&p["amount"])),
                )
                .unwrap();
                diffs.check(&at, "paid", d(&bill["amount_paid"]), paid);
                let payment = PaymentStatus::of(paid, sums.total);
                diffs.same(
                    &at,
                    "payment status",
                    text(&bill["payment_status"]),
                    payment.name(),
                );
                let credited =
                    Dec4::sum(list(&bill["credits"]).iter().map(|c| d(&c["amount"]))).unwrap();
                let open =
                    open_amount(sums.total, d(&bill["late_fee_amount"]), paid, credited).unwrap();
                diffs.check(&at, "open", d(&bill["outstanding_amount"]), open);

                // Credit notes.
                let wanted_credits = spec.map(|s| list(&s["credits"])).unwrap_or_default();
                assert_eq!(wanted_credits.len(), list(&bill["credits"]).len(), "{at}");
                let mut fully_credited = false;
                for (n, (ask, old)) in wanted_credits
                    .iter()
                    .zip(list(&bill["credits"]))
                    .enumerate()
                {
                    credits += 1;
                    let at = format!("{at} credit {n}");
                    let subtotal = d(&bill["subtotal"]);
                    let new = match text(&ask["kind"]) {
                        "amount" => {
                            let line = amount_credit_line(d(&ask["amount"]));
                            let rates = Rates::default();
                            (vec![line], credit_totals(&[], &rates, None, decimals))
                        }
                        kind => {
                            let wanted: Option<HashMap<i64, Option<Dec4>>> = (kind == "partial")
                                .then(|| {
                                    list(&ask["items"])
                                        .iter()
                                        .map(|i| (i["line"].as_i64().unwrap(), opt(&i["quantity"])))
                                        .collect()
                                });
                            let lines = credit_lines(
                                &items,
                                discount_of(bill),
                                subtotal,
                                wanted.as_ref(),
                                decimals,
                            )
                            .unwrap();
                            let full = (kind == "full").then_some(&sums);
                            let sums = credit_totals(&lines, &rates_of(bill), full, decimals);
                            (lines, sums)
                        }
                    };
                    let lines = new.0;
                    let sums = if text(&ask["kind"]) == "amount" {
                        credit_totals(&lines, &Rates::default(), None, decimals).unwrap()
                    } else {
                        new.1.unwrap()
                    };
                    diffs.check(&at, "subtotal", d(&old["subtotal"]), sums.subtotal);
                    diffs.check(&at, "tax", d(&old["tax_amount"]), sums.tax);
                    diffs.check(&at, "total", d(&old["total_amount"]), sums.total);
                    assert_eq!(lines.len(), list(&old["lines"]).len(), "{at}");
                    for (i, (line, was)) in lines.iter().zip(list(&old["lines"])).enumerate() {
                        diffs.check(
                            &at,
                            &format!("line {i}"),
                            d(&was["total_amount"]),
                            line.line.net,
                        );
                        diffs.check(
                            &at,
                            &format!("quantity {i}"),
                            d(&was["quantity"]),
                            line.quantity,
                        );
                        diffs.check(
                            &at,
                            &format!("discount {i}"),
                            d(&was["discount_amount"]),
                            line.discount_amount,
                        );
                    }
                    if text(&ask["kind"]) == "full" && ask["auto_issue"].as_bool().unwrap_or(true) {
                        fully_credited = true;
                    }
                }

                // The status: what the person set, then payments, then a full credit note.
                let asked = spec.and_then(|s| s["status"].as_str()).unwrap_or("draft");
                let mut status = Status::parse(asked).unwrap();
                if paid > Dec4::ZERO {
                    status = status_after_payment(status, payment);
                }
                if fully_credited {
                    status = Status::Cancelled;
                }
                diffs.same(&at, "status", text(&bill["status"]), status.name());
            }
        }
        assert_eq!((bills, credits), (110, 9));
        let expected: BTreeSet<String> = CHANGED.iter().map(|s| (*s).to_owned()).collect();
        let unexpected: Vec<_> = diffs.0.difference(&expected).collect();
        let gone: Vec<_> = expected.difference(&diffs.0).collect();
        assert!(
            unexpected.is_empty() && gone.is_empty(),
            "new differences:\n{unexpected:#?}\nnot seen:\n{gone:#?}"
        );
    }

    /// The entries on the hours lines of a bill, as the grouping sees them.
    fn entries_of(scenario: &Value, result: &Value, keys: &[&str]) -> Vec<(String, Entry)> {
        let named = |folder: &str, key: &Value, field: &str| -> Option<Named> {
            let at = list(&scenario[folder])
                .iter()
                .position(|x| x["key"] == *key)?;
            Some(Named {
                id: at as i64 + 1,
                name: text(&scenario[folder][at][field]).to_owned(),
            })
        };
        list(&result["hours"])
            .iter()
            .enumerate()
            .filter(|(_, h)| keys.contains(&text(&h["key"])))
            .map(|(i, h)| {
                let seconds = h["duration_seconds"].as_i64().unwrap();
                // Prepaid hours are taken off before the entry reaches the bill.
                let hours = hours_of_seconds(seconds)
                    .unwrap()
                    .sub(d(&h["prepaid_hours"]))
                    .unwrap();
                let rate = d(&h["rate"]).round_to(2).unwrap();
                let entry = Entry {
                    id: i as i64 + 1,
                    hours,
                    rate,
                    task: named("tasks", &h["task"], "name"),
                    person: named("users", &h["user"], "full_name").unwrap(),
                    project: named("projects", &h["project"], "name"),
                    start: h["start"]
                        .as_str()
                        .map(|s| Instant::parse(&format!("{s}Z")).unwrap()),
                };
                (text(&h["key"]).to_owned(), entry)
            })
            .collect()
    }

    #[test]
    fn hours_become_the_same_lines_as_before() {
        let mut checked = 0;
        let mut diffs = Vec::new();
        for (name, scenario, result) in scenarios() {
            for bill in list(&result["bills"]) {
                // A cancelled bill has given its entries back: its lines no longer name them.
                let old: Vec<&Value> = list(&bill["lines"])
                    .iter()
                    .filter(|l| l["kind"] == "time" && !list(&l["time_entries"]).is_empty())
                    .collect();
                if old.is_empty() {
                    continue;
                }
                let spec = list(&scenario["bills"])
                    .iter()
                    .find(|b| b["key"] == bill["key"]);
                let layout = spec
                    .and_then(|s| s["hours"]["layout"].as_str())
                    .and_then(Layout::parse)
                    .unwrap_or_else(|| {
                        Layout::from_switches(
                            scenario["office"]["invoice_group_time_entries"].as_bool(),
                            None,
                        )
                    });
                let mut keys: Vec<&str> = old
                    .iter()
                    .flat_map(|l| list(&l["time_entries"]))
                    .map(text)
                    .collect();
                // The old program left e2 (18 s, 0.005 h) and e3 (14 s) off this bill. 0.005 h is
                // 0.01 h half up (MONEY.md 1), so e2 is billed now; e3 stays unbilled (MONEY.md 7).
                let half_up = name == "hours_rounding_quantities";
                if half_up {
                    keys.extend(["e2", "e3"]);
                }
                let entries = entries_of(&scenario, &result, &keys);
                assert_eq!(entries.len(), keys.len(), "{name}");
                let just: Vec<Entry> = entries.iter().map(|(_, e)| e.clone()).collect();
                let new = group_hours(layout, &just).unwrap();
                let key_of =
                    |id: &i64| entries.iter().find(|(_, e)| e.id == *id).unwrap().0.clone();
                let left_out: Vec<String> = new.left_out.iter().map(key_of).collect();
                assert_eq!(
                    left_out,
                    if half_up { vec!["e3"] } else { vec![] },
                    "{name}"
                );
                let new: Vec<(Dec4, Dec4, Vec<String>)> = new
                    .lines
                    .iter()
                    .map(|l| {
                        (
                            l.quantity,
                            l.unit_price,
                            l.entry_ids.iter().map(key_of).collect(),
                        )
                    })
                    .collect();
                let old: Vec<(Dec4, Dec4, Vec<String>)> = old
                    .iter()
                    .map(|l| {
                        let keys = list(&l["time_entries"])
                            .iter()
                            .map(|k| text(k).to_owned())
                            .collect();
                        (d(&l["quantity"]), d(&l["unit_price"]), keys)
                    })
                    .collect();
                checked += 1;
                // MONEY.md 1: 0.125 h is 0.13, also on a bill (the old program billed 0.12).
                let old: Vec<_> = old
                    .into_iter()
                    .map(|(quantity, price, keys)| match keys[0].as_str() {
                        "e5" if half_up => (Dec4::parse("0.26").unwrap(), price, keys),
                        "e1" if half_up => {
                            let keys = ["e1", "e2", "e4"].map(str::to_owned).to_vec();
                            (Dec4::parse("1.65").unwrap(), price, keys)
                        }
                        _ => (quantity, price, keys),
                    })
                    .collect();
                if new != old {
                    diffs.push(format!("{name} {}: {old:?} -> {new:?}", text(&bill["key"])));
                }
            }
        }
        assert!(checked > 20, "{checked}");
        assert!(diffs.is_empty(), "{diffs:#?}");
    }

    /// The one bill whose hours changed, from the entries to the money.
    #[test]
    fn the_bill_of_half_hours_now_says_what_the_report_says() {
        let (_, scenario, result) = scenarios()
            .into_iter()
            .find(|(name, ..)| name == "hours_rounding_quantities")
            .unwrap();
        let keys = ["e1", "e2", "e3", "e4", "e5", "e6"];
        let entries: Vec<Entry> = entries_of(&scenario, &result, &keys)
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let lines: Vec<Line> = group_hours(Layout::Task, &entries)
            .unwrap()
            .lines
            .iter()
            .map(|l| {
                let item = Item {
                    quantity: l.quantity,
                    unit_price: l.unit_price,
                    ..Item::default()
                };
                Line::new(line_amount(&item, 2).unwrap())
            })
            .collect();
        let bill = &result["bills"][0];
        let sums = totals(&lines, &rates_of(bill), discount_of(bill), 2).unwrap();
        // The old bill said 187.00; its own report said 191.00 for the same hours.
        assert_eq!(d(&result["report"]["billable_money"]), sums.subtotal);
        assert_eq!(
            (sums.subtotal, sums.tax, sums.total),
            (
                Dec4::parse("191").unwrap(),
                Dec4::parse("40.11").unwrap(),
                Dec4::parse("231.11").unwrap()
            )
        );
    }
}
