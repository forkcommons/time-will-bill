use twb_core::Dec4;
use twb_core::serde_json::json;
use twb_taxes::math::*;
use twb_taxes::words::*;

fn d(text: &str) -> Dec4 {
    Dec4::parse(text).unwrap()
}

fn line(net: &str, rate: &str) -> Line {
    Line {
        rate: Some(d(rate)),
        ..Line::new(d(net))
    }
}

fn two(tax2: &str, compound: bool) -> Rates {
    Rates {
        rate: d("5"),
        tax2_rate: Some(d(tax2)),
        compound,
        category: None,
    }
}

#[test]
fn a_compound_second_tax_is_on_the_price_plus_the_first_tax() {
    let lines = [line("100", "5")];
    let simple = totals(&lines, &two("10", false), Discount::default(), 2).unwrap();
    let compound = totals(&lines, &two("10", true), Discount::default(), 2).unwrap();
    assert_eq!((simple.tax2, simple.tax), (d("10"), d("15")));
    assert_eq!((compound.tax2, compound.tax), (d("10.5"), d("15.5")));
    assert_eq!(compound.tax_lines[1].taxable, d("105"));
}

#[test]
fn a_rate_keeps_four_decimals_and_money_the_decimals_of_its_currency() {
    let lines = [line("1000000", "8.8756")];
    let euro = totals(&lines, &Rates::default(), Discount::default(), 2).unwrap();
    assert_eq!(euro.tax, d("88756"));
    let yen = [line("1001", "10")];
    let yen = totals(&yen, &Rates::default(), Discount::default(), 0).unwrap();
    assert_eq!((yen.tax, yen.total), (d("100"), d("1101")));
    let dinar = [line("10.555", "10")];
    let dinar = totals(&dinar, &Rates::default(), Discount::default(), 3).unwrap();
    assert_eq!((dinar.tax, dinar.total), (d("1.056"), d("11.611")));
}

#[test]
fn two_vat_letters_with_one_rate_print_as_one_row() {
    let mut reverse = line("100", "21");
    reverse.category = Some("l".into());
    let lines = [line("100", "21"), reverse];
    let t = totals(&lines, &Rates::default(), Discount::default(), 2).unwrap();
    assert_eq!(t.tax_lines.len(), 2);
    let rows = printed_rows(&t.tax_lines, d("21")).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].amount, d("42"));
}

#[test]
fn a_bill_without_lines_prints_one_row_with_its_rate() {
    let t = totals(&[], &Rates::default(), Discount::default(), 2).unwrap();
    let rows = printed_rows(&t.tax_lines, d("21")).unwrap();
    assert_eq!((rows[0].rate, rows[0].amount), (d("21"), Dec4::ZERO));
}

#[test]
fn tax_lines_go_out_with_kind_rate_compound_taxable_and_amount() {
    let t = totals(
        &[line("100", "5")],
        &two("10", true),
        Discount::default(),
        2,
    )
    .unwrap();
    assert_eq!(
        twb_core::serde_json::to_value(&t.tax_lines[1]).unwrap(),
        json!({"kind": "second", "category": "", "rate": 10, "compound": true, "taxable": 105, "amount": 10.5})
    );
}

#[test]
fn numbers_too_large_are_refused() {
    let lines = [line("900000000000000", "100")];
    assert!(
        totals(
            &lines,
            &two("100", true),
            Discount {
                percent: d("33.33"),
                amount: Dec4::ZERO
            },
            2
        )
        .is_err()
    );
}

#[test]
fn an_imported_bill_tells_whether_its_second_tax_was_compound() {
    let lines = [ImportedLine {
        amount: d("100"),
        taxed: true,
        taxed2: true,
    }];
    let check = |second: &str| {
        imported_tax_check(&lines, Dec4::ZERO, (d("5"), d("10")), (d("5"), d(second))).unwrap()
    };
    assert_eq!(
        check("10"),
        ImportCheck {
            needs_notes: false,
            compound: false
        }
    );
    assert_eq!(
        check("10.50"),
        ImportCheck {
            needs_notes: false,
            compound: true
        }
    );
    assert_eq!(
        check("11"),
        ImportCheck {
            needs_notes: true,
            compound: false
        }
    );
}

#[test]
fn a_typed_tax_rate_takes_a_comma_or_a_point_and_four_decimals() {
    assert_eq!(parse_rate(" 8,875 ").unwrap(), d("8.875"));
    assert_eq!(parse_rate("8.87555").unwrap(), d("8.8756"));
    assert_eq!(parse_rate("100").unwrap(), d("100"));
    assert_eq!(parse_rate("-0").unwrap(), Dec4::ZERO);
    for bad in ["", "  ", "1,000.5", "1,2,3", "abc", "nan"] {
        assert_eq!(
            parse_rate(bad).unwrap_err().message,
            "Tax rate must be a number",
            "{bad}"
        );
    }
    for bad in ["-1", "-0.00001", "100.00001", "101"] {
        assert_eq!(
            parse_rate(bad).unwrap_err().message,
            "Tax rate must be between 0 and 100",
            "{bad}"
        );
    }
    assert_eq!(parse_rate_value(&json!(21.5)).unwrap(), d("21.5"));
    assert!(parse_rate_value(&json!(true)).is_err());
}

#[test]
fn a_yes_or_no_is_true_false_1_or_0() {
    for (value, expected) in [
        (json!(true), true),
        (json!("TRUE"), true),
        (json!(1), true),
        (json!("0"), false),
        (json!(false), false),
    ] {
        assert_eq!(parse_flag(&value, "compound").unwrap(), expected);
    }
    for bad in [json!("yes"), json!(2), json!(null), json!(1.0)] {
        assert!(parse_flag(&bad, "compound").is_err(), "{bad}");
    }
    for ticked in ["1", "true", " Yes ", "y", "ON"] {
        assert!(is_ticked(ticked), "{ticked}");
    }
    assert!(!is_ticked("0") && !is_ticked(""));
}

#[test]
fn a_rate_prints_without_useless_zeros() {
    assert_eq!(format_rate(d("8.8750")), "8.875");
    assert_eq!(format_rate(d("21.00")), "21");
    assert_eq!(rate_text(d("21")), "21.00");
    assert_eq!(rate_text(d("8.5")), "8.50");
    assert_eq!(rate_text(d("8.8756")), "8.8756");
}

#[test]
fn offices_with_dollars_say_tax_and_others_vat() {
    assert_eq!(TAX_WORD_CURRENCIES, ["USD", "CAD", "AUD", "NZD"]);
    assert_eq!((tax_word("usd"), tax_word("EUR")), ("Tax", "VAT"));
    assert!(!uses_vat("NZD") && uses_vat("GBP"));
    assert_eq!(
        (default_vat_letter("CAD"), default_vat_letter("EUR")),
        ("", "S")
    );
    assert_eq!(
        (paper_for("CAD"), paper_for("AUD"), paper_for("EUR")),
        ("Letter", "A4", "A4")
    );
}

#[test]
fn the_vat_categories_are_the_nine_of_the_old_program() {
    assert_eq!(
        VAT_CATEGORIES,
        ["S", "Z", "E", "AE", "K", "G", "O", "L", "M"]
    );
    assert_eq!(
        VAT_EXEMPTION_PRESETS.map(|p| p.0),
        [
            "at_kleinunternehmer",
            "de_kleinunternehmer",
            "reverse_charge"
        ]
    );
}

#[test]
fn an_electronic_bill_resolves_its_vat_letter_rate_and_reason() {
    let fields = |c: &str| VatFields {
        category: Some(c.into()),
        ..VatFields::default()
    };
    let none = VatFields::default();
    let standard = resolve_vat_category(d("21"), &none, &none);
    assert_eq!(
        (standard.category.as_str(), standard.rate, standard.reason),
        ("S", d("21"), None)
    );
    assert_eq!(resolve_vat_category(Dec4::ZERO, &none, &none).category, "E");
    assert_eq!(
        resolve_vat_category(d("21"), &fields("xx"), &none).category,
        "S"
    );
    let reverse = resolve_vat_category(d("21"), &fields("ae"), &none);
    assert_eq!(reverse.rate, Dec4::ZERO);
    assert_eq!(reverse.code.as_deref(), Some("VATEX-EU-AE"));
    assert_eq!(reverse.reason.as_deref(), Some("Reverse charge"));
    for (letter, code) in [
        ("K", "VATEX-EU-IC"),
        ("G", "VATEX-EU-G"),
        ("O", "VATEX-EU-O"),
        ("E", "VATEX-EU-O"),
    ] {
        assert_eq!(
            resolve_vat_category(d("5"), &none, &fields(letter))
                .code
                .as_deref(),
            Some(code)
        );
    }
    let zero = resolve_vat_category(d("21"), &fields("Z"), &fields("E"));
    assert_eq!(
        (zero.category.as_str(), zero.rate, zero.code),
        ("Z", Dec4::ZERO, None)
    );
}

#[test]
fn an_electronic_bill_refuses_a_second_tax() {
    assert!(refuse_second_tax(None, Dec4::ZERO).is_ok());
    assert!(refuse_second_tax(Some(Dec4::ZERO), Dec4::ZERO).is_err());
    assert!(refuse_second_tax(None, d("0.01")).is_err());
}

#[test]
fn fatturapa_takes_its_letter_and_nature_code_from_the_bill() {
    assert_eq!(fatturapa_category(Some("ae"), Some("Z")), "AE");
    assert_eq!(fatturapa_category(Some(" "), Some("z")), "Z");
    assert_eq!(fatturapa_category(None, None), "S");
    let codes = ["Z", "O", "E", "AE", "K", "G", "S"].map(natura_for_category);
    assert_eq!(
        codes,
        [
            Some("N2.2"),
            Some("N2.2"),
            Some("N4"),
            Some("N6.9"),
            Some("N3.2"),
            Some("N3.1"),
            None
        ]
    );
}

#[test]
fn a_credit_note_has_one_row_of_tax_in_electronic_bills() {
    assert_eq!(
        credit_breakdown(None, d("21"), d("100"), d("21")).category,
        "S"
    );
    assert_eq!(
        credit_breakdown(None, Dec4::ZERO, d("100"), Dec4::ZERO).category,
        "Z"
    );
    assert_eq!(
        credit_breakdown(Some("AE"), Dec4::ZERO, d("100"), Dec4::ZERO).category,
        "AE"
    );
}

#[test]
fn the_tax_number_printed_is_the_vat_number_else_the_registration_number() {
    assert_eq!(tax_number(Some("V1"), Some("R1")), Some("V1"));
    assert_eq!(tax_number(Some(" "), Some("R1")), Some("R1"));
    assert_eq!(tax_number(None, None), None);
}

#[test]
fn the_tax_of_a_scanned_receipt_is_the_number_after_tax_or_vat() {
    assert_eq!(
        tax_from_receipt_text("Total 12.10\nVAT: €2.10"),
        Some(d("2.10"))
    );
    assert_eq!(
        tax_from_receipt_text("Sales Tax $1,200.50."),
        Some(d("1200.50"))
    );
    assert_eq!(tax_from_receipt_text("TAXI 12.00"), None);
    assert_eq!(tax_from_receipt_text("nothing"), None);
}

#[test]
fn the_tax_lines_of_a_credit_note_add_up_to_its_tax() {
    // Credited lines carry their own rate; the second tax is not on all of them.
    let mut goods = line("-10.01", "9");
    goods.tax2_applies = false;
    let lines = [line("100.05", "21"), goods];
    let t = totals(&lines, &two("5", true), Discount::default(), 2).unwrap();
    let sum = Dec4::sum(t.tax_lines.iter().map(|l| l.amount)).unwrap();
    assert_eq!((sum, t.first_tax.add(t.tax2).unwrap()), (t.tax, t.tax));
    assert_eq!(t.tax_lines.last().unwrap().kind, Kind::Second);
}
