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

/// What counts as money owed: nothing for a written off or cancelled bill.
pub fn owed(status: Status, open: Dec4) -> Dec4 {
    match status {
        Status::Cancelled | Status::WrittenOff => Dec4::ZERO,
        _ => open,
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
