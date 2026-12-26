//! The rules of bill math that the old results do not reach.

use std::collections::HashMap;

use twb_bills::math::*;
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

fn entry(id: i64, hours: &str, rate: &str, task: Option<&str>, person: &str, hour: u32) -> Entry {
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
    assert_eq!(owed(Status::Overdue, open), d("66"));
    assert_eq!(owed(Status::WrittenOff, open), Dec4::ZERO);
    assert_eq!(owed(Status::Cancelled, open), Dec4::ZERO);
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
