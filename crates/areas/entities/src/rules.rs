//! Pure rules of the legal-entities area: number formats, tokens, printed numbers,
//! overlap checks and tax-rate reading. No database and no clock.

use std::collections::BTreeSet;

use twb_core::{Date, Dec4, Error, Result};

/// The statuses of a legal entity, a payment account, a series and a client legal entity.
pub const STATUSES: [&str; 2] = ["active", "archived"];

/// VAT categories the entity defaults accept (as the old route).
pub const VAT_CATEGORIES: [&str; 9] = ["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];

/// Logo file endings the upload accepts: the two formats the PDF prints.
pub const LOGO_EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];

/// Tokens a number format may hold.
pub const SERIES_TOKENS: [&str; 5] = ["YYYY", "YY", "MM", "DD", "SEQ"];

/// Tokens a printed format may hold.
pub const PRINTED_TOKENS: [&str; 6] = ["YYYY", "YY", "MM", "DD", "SEQ", "NUMBER"];

/// Prefix of a draft's placeholder number.
pub const DRAFT_PREFIX: &str = "DRAFT-";

/// A printed format without a choice.
pub const DEFAULT_PRINTED_FORMAT: &str = "{NUMBER}";

/// The month an invoice is for: the month before the issue date (invoices go out after month end).
pub fn billing_period(issue_date: Date) -> (i32, u32) {
    let (year, month) = (issue_date.year(), issue_date.month());
    if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    }
}

/// All `{TOKEN}` names in a text, in order (only letters, as old `_ANY_TOKEN`).
pub fn any_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_uppercase() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '}' {
                out.push(chars[i + 1..j].iter().collect());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Replace only the given `{TOKEN}` names. Other braces stay as typed (old `_TOKEN.sub`).
pub fn replace_known_tokens(text: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_uppercase() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '}' {
                let name: String = chars[i + 1..j].iter().collect();
                if let Some((_, value)) = values.iter().find(|(k, _)| *k == name) {
                    out.push_str(value);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn two_digits(value: u32) -> String {
    format!("{value:02}")
}

/// Fill an entity's number format. `{YYYY}`/`{YY}`/`{MM}` are the billing period,
/// `{DD}` the issue day, `{SEQ}` the given seq (else the counter plus one).
pub fn format_invoice_number(
    number_format: &str,
    number_counter: i64,
    issue_date: Date,
    seq: Option<i64>,
    period: Option<Date>,
) -> Option<String> {
    let fmt = number_format.trim();
    if fmt.is_empty() {
        return None;
    }
    let (year, month) = match period {
        Some(p) => (p.year(), p.month()),
        None => billing_period(issue_date),
    };
    let values = [
        ("YYYY", format!("{year:04}")),
        ("YY", two_digits((year % 100).unsigned_abs())),
        ("MM", two_digits(month)),
        ("DD", two_digits(issue_date.day())),
        ("SEQ", (seq.unwrap_or(number_counter + 1)).to_string()),
    ];
    Some(replace_known_tokens(fmt, &values))
}

/// True when the entity's format uses `{SEQ}`.
pub fn uses_seq(number_format: &str) -> bool {
    number_format.contains("{SEQ}")
}

/// Fill a series' number format. With `reset_yearly`, the year is the issue date's and
/// `{MM}` is the billing period's month; without it, `{YYYY}`/`{YY}`/`{MM}` are the period's.
pub fn format_series_number(
    number_format: &str,
    reset_yearly: bool,
    seq: Option<i64>,
    issue_date: Date,
    period: Option<Date>,
) -> String {
    let (year, month) = if reset_yearly {
        let month = match period {
            Some(p) => p.month(),
            None => billing_period(issue_date).1,
        };
        (issue_date.year(), month)
    } else {
        match period {
            Some(p) => (p.year(), p.month()),
            None => billing_period(issue_date),
        }
    };
    let values = [
        ("YYYY", format!("{year:04}")),
        ("YY", two_digits((year % 100).unsigned_abs())),
        ("MM", two_digits(month)),
        ("DD", two_digits(issue_date.day())),
        ("SEQ", seq.map(|s| s.to_string()).unwrap_or_default()),
    ];
    replace_known_tokens(number_format, &values)
}

/// Match a filled pattern with one `\d+` placeholder (the marker character `\u{0}`).
fn match_marker(filled: &str, number: &str) -> Option<i64> {
    let (prefix, suffix) = filled.split_once('\u{0}')?;
    if !number.starts_with(prefix) || !number.ends_with(suffix) {
        return None;
    }
    if number.len() <= prefix.len() + suffix.len() {
        return None;
    }
    let middle = &number[prefix.len()..number.len() - suffix.len()];
    if middle.is_empty() || !middle.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    middle.parse().ok()
}

/// The `{SEQ}` value if `number` is the series' format filled for this issue date, else None.
pub fn series_seq_of(
    number_format: &str,
    reset_yearly: bool,
    number: &str,
    issue_date: Date,
    period: Option<Date>,
) -> Option<i64> {
    if number.is_empty() || !number_format.contains("{SEQ}") {
        return None;
    }
    let (year, month) = if reset_yearly {
        let month = match period {
            Some(p) => p.month(),
            None => billing_period(issue_date).1,
        };
        (issue_date.year(), month)
    } else {
        match period {
            Some(p) => (p.year(), p.month()),
            None => billing_period(issue_date),
        }
    };
    let values = [
        ("YYYY", format!("{year:04}")),
        ("YY", two_digits((year % 100).unsigned_abs())),
        ("MM", two_digits(month)),
        ("DD", two_digits(issue_date.day())),
        ("SEQ", "\u{0}".to_owned()),
    ];
    let filled = replace_known_tokens(number_format, &values);
    match_marker(&filled, number)
}

/// The `{SEQ}` value if `number` is the entity's format filled for this issue date, else None.
pub fn entity_seq_of(
    number_format: &str,
    number: &str,
    issue_date: Date,
    period: Option<Date>,
) -> Option<i64> {
    if number.is_empty() || !uses_seq(number_format) {
        return None;
    }
    series_seq_of(number_format, false, number, issue_date, period)
}

/// True when `number` is one the series makes (a format without `{SEQ}`: the number or number-N).
pub fn number_fits_series(
    number_format: &str,
    reset_yearly: bool,
    number: &str,
    issue_date: Date,
    period: Option<Date>,
) -> bool {
    if number_format.contains("{SEQ}") {
        return series_seq_of(number_format, reset_yearly, number, issue_date, period).is_some();
    }
    let base = format_series_number(number_format, reset_yearly, None, issue_date, period);
    if number.is_empty() {
        return false;
    }
    if number == base {
        return true;
    }
    match number
        .strip_prefix(&base)
        .and_then(|rest| rest.strip_prefix('-'))
    {
        Some(tail) => !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

/// What the client sees for `number`: the series' printed format, or the number when it doesn't fit.
pub fn format_printed_number(
    number_format: &str,
    printed_format: &str,
    reset_yearly: bool,
    number: &str,
    seq: Option<i64>,
    issue_date: Date,
    period: Option<Date>,
) -> String {
    if number.is_empty()
        || !number_fits_series(number_format, reset_yearly, number, issue_date, period)
    {
        return number.to_owned();
    }
    let (year, month) = if reset_yearly {
        let month = match period {
            Some(p) => p.month(),
            None => billing_period(issue_date).1,
        };
        (issue_date.year(), month)
    } else {
        match period {
            Some(p) => (p.year(), p.month()),
            None => billing_period(issue_date),
        }
    };
    let values = [
        ("YYYY", format!("{year:04}")),
        ("YY", two_digits((year % 100).unsigned_abs())),
        ("MM", two_digits(month)),
        ("DD", two_digits(issue_date.day())),
        ("SEQ", seq.map(|s| s.to_string()).unwrap_or_default()),
        ("NUMBER", number.to_owned()),
    ];
    let printed_format = if printed_format.trim().is_empty() {
        DEFAULT_PRINTED_FORMAT
    } else {
        printed_format
    };
    let out = replace_known_tokens(printed_format, &values);
    if out.is_empty() {
        number.to_owned()
    } else {
        out
    }
}

/// The format with every token replaced by one marker: two series that compare equal make the same numbers.
pub fn marker_format(number_format: &str) -> String {
    let chars: Vec<char> = number_format.trim().chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_uppercase() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '}' {
                out.push('\u{0}');
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// A sample number for the overlap check (old `_sample_number`).
pub fn sample_number(number_format: &str) -> String {
    let chars: Vec<char> = number_format.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_uppercase() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '}' {
                let name: String = chars[i + 1..j].iter().collect();
                let value = match name.as_str() {
                    "YYYY" => "2026",
                    "YY" => "26",
                    "MM" => "11",
                    "DD" => "30",
                    "SEQ" => "1",
                    _ => "",
                };
                out.push_str(value);
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Literal(String),
    Digits,
}

fn format_parts(number_format: &str) -> Vec<Part> {
    let chars: Vec<char> = number_format.chars().collect();
    let mut parts: Vec<Part> = Vec::new();
    let mut literal = String::new();
    let mut i = 0;
    let push_literal = |parts: &mut Vec<Part>, text: &str| {
        if text.is_empty() {
            return;
        }
        if let Some(Part::Literal(last)) = parts.last_mut() {
            last.push_str(text);
        } else {
            parts.push(Part::Literal(text.to_owned()));
        }
    };
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_uppercase() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '}' {
                push_literal(&mut parts, &literal);
                literal.clear();
                parts.push(Part::Digits);
                i = j + 1;
                continue;
            }
        }
        literal.push(chars[i]);
        i += 1;
    }
    push_literal(&mut parts, &literal);
    parts
}

fn match_parts(parts: &[Part], text: &str) -> bool {
    match parts {
        [] => text.is_empty(),
        [Part::Literal(literal), rest @ ..] => match text.strip_prefix(literal.as_str()) {
            Some(tail) => match_parts(rest, tail),
            None => false,
        },
        [Part::Digits, rest @ ..] => {
            // \d+ : at least one digit, any length.
            for (index, ch) in text.char_indices() {
                if !ch.is_ascii_digit() {
                    break;
                }
                let end = index + ch.len_utf8();
                if match_parts(rest, &text[end..]) {
                    return true;
                }
            }
            false
        }
    }
}

/// True when `text` is what the format can make (every token is `\d+`).
pub fn matches_format(number_format: &str, text: &str) -> bool {
    match_parts(&format_parts(number_format.trim()), text)
}

/// A number both formats can make (e.g. `AB261` for `AB{YY}{SEQ}` and `AB{SEQ}`), else None.
pub fn overlapping_example(format_a: &str, format_b: &str) -> Option<String> {
    for (one, other) in [(format_a, format_b), (format_b, format_a)] {
        let sample = sample_number(one);
        if !sample.is_empty() && matches_format(other, &sample) {
            return Some(sample);
        }
    }
    None
}

/// The years the series form asks Next {SEQ} for: this year and the next; in January also the last one.
pub fn next_seq_years(reset_yearly: bool, today: Date) -> Vec<i32> {
    if !reset_yearly {
        return vec![0];
    }
    let mut years = vec![today.year(), today.year() + 1];
    if today.month() == 1 {
        years.insert(0, today.year() - 1);
    }
    years
}

/// Unknown `{TOKEN}` names, sorted and without repeats.
pub fn unknown_tokens(text: &str, known: &[&str]) -> Vec<String> {
    let mut found: BTreeSet<String> = BTreeSet::new();
    for token in any_tokens(text) {
        if !known.contains(&token.as_str()) {
            found.insert(token);
        }
    }
    found.into_iter().collect()
}

/// A tax percentage: 0 to 100, a comma or a point, four decimals (rounded half up).
pub fn parse_tax_rate(text: &str) -> Result<Dec4> {
    let not_a_number = || Error::field("default_tax_rate", "Invalid tax rate format");
    let text = text.trim();
    if text.is_empty() {
        return Err(not_a_number());
    }
    let text = match (text.matches(',').count(), text.contains('.')) {
        (0, _) => text.to_owned(),
        (1, false) => text.replace(',', "."),
        _ => return Err(not_a_number()),
    };
    let rate = Dec4::parse(&text).map_err(|_| not_a_number())?;
    let unsigned = text.trim_start_matches(['+', '-']);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let negative = text.starts_with('-') && unsigned.bytes().any(|b| b != b'0' && b != b'.');
    let whole_trimmed = whole.trim_start_matches('0');
    let over = whole_trimmed.len() > 3
        || (whole_trimmed == "100" && fraction.bytes().any(|b| b != b'0'))
        || (whole_trimmed.len() == 3 && whole_trimmed > "100");
    if negative || over || rate > Dec4::from_int(100).map_err(|_| not_a_number())? {
        return Err(not_a_number());
    }
    Ok(rate)
}

/// Trim a text, cut to `limit` characters, and make empty `None` (old `_clean`).
pub fn clean_field(value: Option<&str>, limit: Option<usize>) -> Option<String> {
    let text = value?.trim();
    let cut: String = match limit {
        Some(n) => text.chars().take(n).collect(),
        None => text.to_owned(),
    };
    let cut = cut.trim();
    if cut.is_empty() {
        None
    } else {
        Some(cut.to_owned())
    }
}

/// Active or archived; anything else is active (old `_save_account` / series / client entity).
pub fn status_or_active(value: Option<&str>) -> &'static str {
    match value {
        Some("archived") => "archived",
        _ => "active",
    }
}

/// Whether the client entity's legal entity file name is an allowed logo.
pub fn logo_extension(filename: &str) -> Option<String> {
    let ext = filename.rsplit_once('.')?.1.to_ascii_lowercase();
    if LOGO_EXTENSIONS.contains(&ext.as_str()) {
        Some(ext)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn an_entity_number_uses_the_billing_period_month() {
        assert_eq!(
            format_invoice_number("EC-{YYYY}-{MM}", 0, day("2026-11-11"), None, None).as_deref(),
            Some("EC-2026-10")
        );
        assert_eq!(
            format_invoice_number("EC-{YYYY}-{MM}", 0, day("2027-01-05"), None, None).as_deref(),
            Some("EC-2026-12")
        );
        assert_eq!(
            format_invoice_number("", 0, day("2026-11-11"), None, None),
            None
        );
        assert_eq!(
            format_invoice_number("INV-{YYYY}-{SEQ}", 4, day("2026-12-01"), None, None).as_deref(),
            Some("INV-2026-5")
        );
        assert_eq!(
            entity_seq_of("INV-{YYYY}-{SEQ}", "INV-2026-7", day("2026-12-01"), None),
            Some(7)
        );
        assert_eq!(
            entity_seq_of("INV-{YYYY}-{SEQ}", "MANUAL-99", day("2026-12-01"), None),
            None
        );
    }

    #[test]
    fn the_series_formats_and_printed_numbers_follow_the_old_rules() {
        let d = day("2026-12-05");
        assert_eq!(
            format_series_number(
                "ACME-{YYYY}-{SEQ}",
                false,
                Some(20),
                d,
                Some(day("2026-11-30"))
            ),
            "ACME-2026-20"
        );
        assert_eq!(
            format_series_number("ACME-{YYYY}-{MM}-{SEQ}", false, Some(20), d, None),
            "ACME-2026-11-20"
        );
        assert_eq!(
            format_series_number("ACME-{YYYY}-{YY}-{MM}-{DD}-{SEQ}", true, Some(20), d, None),
            "ACME-2026-26-11-05-20"
        );
        assert_eq!(
            series_seq_of("CLIENTA-{SEQ}", false, "CLIENTA-20", d, None),
            Some(20)
        );
        assert_eq!(
            series_seq_of("CLIENTA-{SEQ}", false, "CLIENTA-", d, None),
            None
        );
        assert_eq!(
            series_seq_of("CLIENTA-{SEQ}", false, "CLIENTA-2x", d, None),
            None
        );
        assert!(number_fits_series(
            "CLIENTA-{SEQ}",
            false,
            "CLIENTA-20",
            d,
            None
        ));
        assert!(!number_fits_series(
            "CLIENTA-{SEQ}",
            false,
            "INV-OLD-7",
            d,
            None
        ));
        assert!(number_fits_series("AB{YY}", false, "AB26", d, None));
        assert!(number_fits_series("AB{YY}", false, "AB26-2", d, None));
        assert!(!number_fits_series("AB{YY}", false, "AB26-", d, None));
        assert_eq!(
            format_printed_number(
                "CLIENTA-{SEQ}",
                "{SEQ}",
                false,
                "CLIENTA-20",
                Some(20),
                d,
                None
            ),
            "20"
        );
        assert_eq!(
            format_printed_number(
                "CLIENTA-{SEQ}",
                "{NUMBER}",
                false,
                "INV-OLD-7",
                None,
                d,
                None
            ),
            "INV-OLD-7"
        );
        assert_eq!(
            format_printed_number(
                "ACME-{YYYY}-{SEQ}",
                "{YYYY}/{SEQ}",
                false,
                "ACME-2026-20",
                Some(20),
                d,
                Some(day("2026-11-30"))
            ),
            "2026/20"
        );
    }

    #[test]
    fn two_formats_that_can_make_the_same_number_are_found() {
        assert_eq!(
            overlapping_example("AB{YY}{SEQ}", "AB{SEQ}"),
            Some("AB261".to_owned())
        );
        assert_eq!(overlapping_example("A-{SEQ}", "B-{SEQ}"), None);
        assert_eq!(
            marker_format("ACME-{YYYY}-{SEQ}"),
            marker_format("ACME-{YY}-{SEQ}")
        );
        assert_eq!(marker_format("ACME-{YYYY}-{SEQ}"), "ACME-\u{0}-\u{0}");
        assert_eq!(sample_number("AB{YY}{SEQ}"), "AB261");
    }

    #[test]
    fn the_series_form_asks_for_the_right_years() {
        assert_eq!(next_seq_years(false, day("2026-03-04")), vec![0]);
        assert_eq!(next_seq_years(true, day("2026-03-04")), vec![2026, 2027]);
        assert_eq!(
            next_seq_years(true, day("2027-01-10")),
            vec![2026, 2027, 2028]
        );
    }

    #[test]
    fn unknown_tokens_and_tax_rates_follow_the_old_rules() {
        assert_eq!(
            unknown_tokens("INV-{FOO}-{BAR}-{SEQ}-{FOO}", &SERIES_TOKENS),
            vec!["BAR".to_owned(), "FOO".to_owned()]
        );
        assert_eq!(parse_tax_rate("21").unwrap(), Dec4::parse("21").unwrap());
        assert_eq!(
            parse_tax_rate("8,875").unwrap(),
            Dec4::parse("8.875").unwrap()
        );
        assert_eq!(parse_tax_rate("0").unwrap(), Dec4::ZERO);
        assert_eq!(parse_tax_rate("100").unwrap(), Dec4::parse("100").unwrap());
        assert!(parse_tax_rate("101").is_err());
        assert!(parse_tax_rate("-1").is_err());
        assert!(parse_tax_rate("abc").is_err());
        assert!(parse_tax_rate("1,2.3").is_err());
        assert!(parse_tax_rate("100.00001").is_err());
    }
}
