//! Tax words, rates typed by people, VAT letters. No database.

use serde::Serialize;
use ts_rs::TS;
use twb_core::serde_json::Value;
use twb_core::{Dec4, Error, Result};

/// Money of countries where people say "tax", not "VAT", on a bill.
pub const TAX_WORD_CURRENCIES: [&str; 4] = ["USD", "CAD", "AUD", "NZD"];

/// The VAT letters of EN 16931.
pub const VAT_CATEGORIES: [&str; 9] = ["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];

/// Letters that need a reason why there is no tax.
const EXEMPTION_CATEGORIES: [&str; 5] = ["E", "AE", "K", "G", "O"];

/// Name, exemption code, exemption reason.
pub const VAT_EXEMPTION_PRESETS: [(&str, &str, &str); 3] = [
    (
        "at_kleinunternehmer",
        "VATEX-EU-O",
        "Kleinunternehmerregelung §6 Abs. 1 Z 27 UStG",
    ),
    (
        "de_kleinunternehmer",
        "VATEX-EU-O",
        "Steuerfreie Kleinunternehmerleistung gemäß §19 UStG",
    ),
    ("reverse_charge", "VATEX-EU-AE", "Reverse charge"),
];

fn says_tax(currency: &str) -> bool {
    TAX_WORD_CURRENCIES
        .iter()
        .any(|c| c.eq_ignore_ascii_case(currency))
}

/// "Tax" or "VAT", as people say it for bills in this currency. Translate the word when you show it.
pub fn tax_word(currency: &str) -> &'static str {
    if says_tax(currency) { "Tax" } else { "VAT" }
}

/// Whether bills in this currency can need a VAT letter.
pub fn uses_vat(currency: &str) -> bool {
    !says_tax(currency)
}

/// The VAT letter of a bill without one: S. Offices that say "Tax" have no such letters.
pub fn default_vat_letter(currency: &str) -> &'static str {
    if says_tax(currency) { "" } else { "S" }
}

/// Paper that offices with this money use.
pub fn paper_for(currency: &str) -> &'static str {
    if currency.eq_ignore_ascii_case("USD") || currency.eq_ignore_ascii_case("CAD") {
        "Letter"
    } else {
        "A4"
    }
}

/// A tax percentage typed by a person or sent to the API: 0 to 100, a comma or a point, four
/// decimals (more are rounded half up).
pub fn parse_rate(text: &str) -> Result<Dec4> {
    let not_a_number = || Error::invalid("Tax rate must be a number");
    let text = text.trim();
    let text = match (text.matches(',').count(), text.contains('.')) {
        (0, _) => text.to_owned(),
        (1, false) => text.replace(',', "."),
        _ => return Err(not_a_number()),
    };
    let rate = Dec4::parse(&text).map_err(|_| not_a_number())?;
    // The limits are checked on what was typed, before rounding: 100.00001 is too much.
    let negative = text.starts_with('-') && text.bytes().any(|b| (b'1'..=b'9').contains(&b));
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let over = whole.trim_start_matches(['+', '0']) == "100" && fraction.bytes().any(|b| b != b'0');
    if negative || over || rate > Dec4::from_int(100)? {
        return Err(Error::invalid("Tax rate must be between 0 and 100"));
    }
    Ok(rate)
}

/// The same for a JSON value (a number or a text).
pub fn parse_rate_value(value: &Value) -> Result<Dec4> {
    match value {
        Value::String(s) => parse_rate(s),
        Value::Number(n) => parse_rate(&n.to_string()),
        _ => Err(Error::invalid("Tax rate must be a number")),
    }
}

/// A JSON boolean, or true, false, 1 and 0.
pub fn parse_flag(value: &Value, field: &str) -> Result<bool> {
    let read = match value {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        Value::Number(n) => match n.as_i64() {
            Some(1) => Some(true),
            Some(0) => Some(false),
            _ => None,
        },
        _ => None,
    };
    read.ok_or_else(|| Error::invalid(format!("{field} must be true, false, 1, or 0")))
}

/// A tick box of a form: 1, true, yes, y and on are ticked.
pub fn is_ticked(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "1" | "true" | "yes" | "y" | "on"
    )
}

/// A rate without trailing zeros: "8.875", "21".
pub fn format_rate(rate: Dec4) -> String {
    rate.to_string()
}

/// A rate with the decimals it needs, but at least two, as electronic bills write it.
pub fn rate_text(rate: Dec4) -> String {
    let mut text = rate.to_string();
    let decimals = text.split_once('.').map_or(0, |(_, f)| f.len());
    if decimals == 0 {
        text.push('.');
    }
    for _ in decimals..2 {
        text.push('0');
    }
    text
}

/// Electronic bills have one tax per line: a bill with a second tax is refused.
pub fn refuse_second_tax(tax2_rate: Option<Dec4>, tax2_amount: Dec4) -> Result<()> {
    if tax2_rate.is_some() || !tax2_amount.is_zero() {
        return Err(Error::invalid(
            "Electronic invoices cannot include a second tax. Remove the second tax before exporting.",
        ));
    }
    Ok(())
}

/// The VAT fields of a bill, or the office's defaults.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VatFields {
    pub category: Option<String>,
    pub reason: Option<String>,
    pub code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct VatChoice {
    pub category: String,
    pub rate: Dec4,
    pub reason: Option<String>,
    pub code: Option<String>,
}

fn filled(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// The VAT letter, rate, reason and code of an electronic bill: the bill's own, else the office's,
/// else S with a rate and E without one.
pub fn resolve_vat_category(tax_rate: Dec4, bill: &VatFields, office: &VatFields) -> VatChoice {
    let inferred = if tax_rate > Dec4::ZERO { "S" } else { "E" };
    let category = filled(&bill.category)
        .or_else(|| filled(&office.category))
        .map(|c| c.to_uppercase())
        .filter(|c| VAT_CATEGORIES.contains(&c.as_str()))
        .unwrap_or_else(|| inferred.to_owned());
    let mut reason = filled(&bill.reason).or_else(|| filled(&office.reason));
    let mut code = filled(&bill.code).or_else(|| filled(&office.code));
    let mut rate = tax_rate;
    if EXEMPTION_CATEGORIES.contains(&category.as_str()) {
        if reason.is_none() {
            let (text, fallback) = match category.as_str() {
                "AE" => ("Reverse charge", "VATEX-EU-AE"),
                "K" => ("Intra-Community supply", "VATEX-EU-IC"),
                "G" => ("Export outside the EU", "VATEX-EU-G"),
                "O" => ("Not subject to VAT", "VATEX-EU-O"),
                _ => ("VAT exempt", "VATEX-EU-O"),
            };
            reason = Some(text.to_owned());
            code = code.or_else(|| Some(fallback.to_owned()));
        }
        rate = Dec4::ZERO;
    } else {
        reason = None;
        code = None;
        if category == "Z" {
            rate = Dec4::ZERO;
        }
    }
    VatChoice {
        category,
        rate,
        reason,
        code,
    }
}

/// The VAT letter of a FatturaPA bill: the bill's, else the office's, else S.
pub fn fatturapa_category(bill: Option<&str>, office: Option<&str>) -> String {
    [bill, office]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|c| !c.is_empty())
        .unwrap_or("S")
        .to_uppercase()
}

/// FatturaPA's code for a VAT letter on a line without tax.
pub fn natura_for_category(category: &str) -> Option<&'static str> {
    match category.to_uppercase().as_str() {
        "Z" | "O" => Some("N2.2"),
        "E" => Some("N4"),
        "AE" => Some("N6.9"),
        "K" => Some("N3.2"),
        "G" => Some("N3.1"),
        _ => None,
    }
}

/// The tax number to print for a party: the VAT number, else the registration number.
pub fn tax_number<'a>(vat: Option<&'a str>, registration: Option<&'a str>) -> Option<&'a str> {
    [vat, registration]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|v| !v.is_empty())
}

/// The tax amount in the text of a scanned receipt: the number after "TAX" or "VAT".
pub fn tax_from_receipt_text(text: &str) -> Option<Dec4> {
    let lower = text.to_ascii_lowercase();
    ["tax", "vat"].iter().find_map(|word| {
        lower.match_indices(word).find_map(|(at, _)| {
            let after = &lower[at + word.len()..];
            let number = after.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
            if number.len() == after.len() {
                return None;
            }
            let number = number.strip_prefix(['$', '€', '£', '¥']).unwrap_or(number);
            if !number.starts_with(|c: char| c.is_ascii_digit() || c == ',') {
                return None;
            }
            let mut digits = String::new();
            let mut point = false;
            for c in number.chars() {
                match c {
                    '0'..='9' => digits.push(c),
                    ',' if !point => {}
                    '.' if !point => {
                        point = true;
                        digits.push(c);
                    }
                    _ => break,
                }
            }
            Dec4::parse(&digits).ok()
        })
    })
}
