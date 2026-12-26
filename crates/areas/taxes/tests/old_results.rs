//! The tax sums against what the old program printed (tools/compare/results/old, its tax scenarios).
//! Where MONEY.md says the old program was wrong, the new value is written here, with the rule.

use std::path::Path;

use twb_core::Dec4;
use twb_core::serde_json::{Value, from_str};
use twb_taxes::math::{Discount, Kind, Line, Rates, breakdown, printed_rows, totals};

fn load(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tools/compare/results/old")
        .join(format!("{name}.json"));
    from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn d(value: &Value) -> Dec4 {
    Dec4::parse(value.as_str().unwrap()).unwrap()
}

fn opt(value: &Value) -> Option<Dec4> {
    value.as_str().map(|t| Dec4::parse(t).unwrap())
}

/// `(scenario, bill, field, new value)`.
const CHANGED: &[(&str, &str, &str, &str)] = &[
    // MONEY.md 5: each rate is rounded once and the total is the sum of the rows. The old program
    // cut the 21 % row to 20.99 to meet its total of 30.03.
    ("tax_line_rates_mixed", "b1", "tax_amount", "30.04"),
    ("tax_line_rates_mixed", "b1", "first_tax_amount", "30.04"),
    ("tax_line_rates_mixed", "b1", "total_amount", "330.19"),
    ("tax_line_rates_mixed", "b1", "row 21", "21"),
    ("tax_line_rates_mixed", "b1", "line 21", "21"),
    // The same rule: 297.50 x 21 % = 62.475 is 62.48; the old program printed 62.47 to meet 82.66.
    ("discount_invoice_percent", "b1", "tax_amount", "82.67"),
    (
        "discount_invoice_percent",
        "b1",
        "first_tax_amount",
        "82.67",
    ),
    ("discount_invoice_percent", "b1", "total_amount", "592.67"),
    ("discount_invoice_percent", "b1", "row 21", "62.48"),
    ("discount_invoice_percent", "b1", "line 21", "62.48"),
];

fn changed(scenario: &str, bill: &str, field: &str) -> Option<Dec4> {
    CHANGED
        .iter()
        .find(|(s, b, f, _)| *s == scenario && *b == bill && *f == field)
        .map(|c| Dec4::parse(c.3).unwrap())
}

fn check(scenario: &str) -> usize {
    let data = load(scenario);
    let bills = data["bills"].as_array().unwrap();
    for bill in bills {
        let key = bill["key"].as_str().unwrap();
        let at = |field: &str| format!("{scenario} {key} {field}");
        let expect = |field: &str| changed(scenario, key, field).unwrap_or_else(|| d(&bill[field]));
        let mut lines: Vec<Line> = bill["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| Line {
                net: d(&l["line_net"]).round_to(2).unwrap(),
                rate: opt(&l["tax_rate"]),
                tax2_applies: l["tax2_applies"].as_bool().unwrap(),
                category: l["vat_category"].as_str().map(str::to_owned),
            })
            .collect();
        // Billed expenses are taxed at the rate of the bill.
        for e in bill["expenses"].as_array().unwrap() {
            lines.push(Line::new(d(&e["total_amount"])));
        }
        let rates = Rates {
            rate: d(&bill["tax_rate"]),
            tax2_rate: opt(&bill["tax2_rate"]),
            compound: bill["tax2_compound"].as_bool().unwrap(),
            category: None,
        };
        let discount = Discount {
            percent: d(&bill["discount_percent"]),
            amount: d(&bill["discount_amount"]),
        };
        let t = totals(&lines, &rates, discount, 2).unwrap();
        assert_eq!(t.subtotal, expect("subtotal"), "{}", at("subtotal"));
        assert_eq!(t.tax2, expect("tax2_amount"), "{}", at("tax2_amount"));
        assert_eq!(t.tax, expect("tax_amount"), "{}", at("tax_amount"));
        assert_eq!(t.first_tax, expect("first_tax_amount"), "{}", at("first"));
        assert_eq!(t.total, expect("total_amount"), "{}", at("total_amount"));

        let rows = printed_rows(&t.tax_lines, rates.rate).unwrap();
        let old_rows = bill["tax_rows"].as_array().unwrap();
        assert_eq!(rows.len(), old_rows.len(), "{}", at("rows"));
        for (row, old) in rows.iter().zip(old_rows) {
            let kind = match row.kind {
                Kind::First => "first",
                Kind::Second => "second",
            };
            assert_eq!(kind, old["kind"].as_str().unwrap(), "{}", at("kind"));
            assert_eq!(row.rate, d(&old["rate"]), "{}", at("rate"));
            assert_eq!(row.compound, old["compound"].as_bool().unwrap());
            let amount =
                changed(scenario, key, &format!("row {}", row.rate)).unwrap_or(d(&old["amount"]));
            assert_eq!(row.amount, amount, "{} {}", at("row"), row.rate);
        }
        let old_lines = bill["tax_lines"].as_array().unwrap();
        // A bill without lines: the old program gave no tax lines, only the empty printed row.
        assert_eq!(t.tax_lines.len(), old_lines.len(), "{}", at("tax_lines"));
        for (line, old) in t.tax_lines.iter().zip(old_lines) {
            let amount =
                changed(scenario, key, &format!("line {}", line.rate)).unwrap_or(d(&old["amount"]));
            assert_eq!(line.amount, amount, "{} {}", at("line"), line.rate);
            assert_eq!(line.taxable, d(&old["taxable"]), "{}", at("taxable"));
        }
        let old_breakdown = bill["tax_breakdown"].as_array().unwrap();
        let groups = breakdown(&t.tax_lines);
        assert_eq!(groups.len(), old_breakdown.len(), "{}", at("breakdown"));
        for (group, old) in groups.iter().zip(old_breakdown) {
            assert_eq!(group.category, old["category"].as_str().unwrap());
            assert_eq!(group.rate, d(&old["rate"]), "{}", at("breakdown rate"));
            assert_eq!(group.taxable, d(&old["taxable"]), "{}", at("taxable"));
            let tax =
                changed(scenario, key, &format!("line {}", group.rate)).unwrap_or(d(&old["tax"]));
            assert_eq!(group.tax, tax, "{}", at("breakdown tax"));
        }
    }
    bills.len()
}

macro_rules! scenario {
    ($($name:ident: $bills:literal),+ $(,)?) => {$(
        #[test]
        fn $name() {
            assert_eq!(check(stringify!($name)), $bills);
        }
    )+};
}

scenario!(
    tax_two_simple: 3,
    tax_two_compound: 3,
    tax_line_rates_mixed: 2,
    tax_rate_decimals: 5,
    tax_100_percent: 4,
    tax_rule_apply: 4,
    expenses_tax_bill: 2,
    discount_100_percent: 5,
    discount_invoice_percent: 3,
    discount_line: 1,
    minus_lines: 4,
);
