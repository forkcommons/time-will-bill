//! The bill sums against every bill the old program made (tools/compare: scenarios and results/old).
//! Where MONEY.md says the old program was wrong, the new value is written here, with the rule.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use twb_bills::math::*;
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
    assert_eq!(names.len(), 45);
    names
        .into_iter()
        .map(|file| {
            let load = |folder: &str| -> Value {
                from_str(&std::fs::read_to_string(dir.join(folder).join(&file)).unwrap()).unwrap()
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
                        let wanted: Option<HashMap<i64, Option<Dec4>>> =
                            (kind == "partial").then(|| {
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
    assert_eq!((bills, credits), (109, 8));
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
            let key_of = |id: &i64| entries.iter().find(|(_, e)| e.id == *id).unwrap().0.clone();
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
