//! Reading receipts: text with Tesseract when it is installed, and the number, date, vendor and
//! currency of the text (`app/utils/ocr.py`, `app/services/enhanced_ocr_service.py`).

use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use regex::Regex;
use twb_core::axum::http::StatusCode;
use twb_core::{Date, Dec4, Error, Result};

/// What `parse_receipt_data` reads from the text of a receipt.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
#[ts(rename = "ReceiptData")]
pub struct ReceiptData {
    pub vendor: Option<String>,
    pub date: Option<Date>,
    pub total: Option<Dec4>,
    pub tax: Option<Dec4>,
    pub subtotal: Option<Dec4>,
    pub items: Vec<ItemAmount>,
    pub currency: String,
    pub raw_text: String,
}

/// A line item in JSON.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
pub struct ItemAmount {
    pub description: String,
    pub amount: Dec4,
}

/// What the receipt form gets filled with.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
pub struct Suggestions {
    pub vendor: Option<String>,
    pub title: Option<String>,
    pub amount: Option<Dec4>,
    pub tax_amount: Option<Dec4>,
    pub expense_date: Option<Date>,
    pub currency_code: Option<String>,
}

/// The richer reading of `EnhancedOCRService`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
pub struct EnhancedReceipt {
    pub raw_text: String,
    pub merchant: Option<String>,
    pub date: Option<String>,
    pub total: Option<Dec4>,
    pub tax: Option<Dec4>,
    pub items: Vec<ItemAmount>,
    pub currency: Option<String>,
    pub receipt_number: Option<String>,
    pub confidence: Dec4,
}

/// An amount found in the text with the words before it.
#[derive(Debug, Clone, PartialEq)]
pub struct AmountInfo {
    pub amount: Dec4,
    pub label: String,
    pub symbol: String,
    pub currency: String,
}

/// True when the `tesseract` program is on the path and can read English. Checked once.
pub fn is_ocr_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let mut command = Command::new("tesseract");
        command.arg("--list-langs");
        hide_window(&mut command);
        command
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|out| {
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .any(|line| line.trim() == "eng")
            })
    })
}

fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// The `lang` of a scan: three-letter Tesseract codes, one or more with `+`.
pub fn check_lang(lang: &str) -> Result<String> {
    let text = lang.trim().to_ascii_lowercase();
    let text = if text.is_empty() {
        "eng".to_owned()
    } else {
        text
    };
    let good = text
        .split('+')
        .all(|part| part.len() == 3 && part.chars().all(|c| c.is_ascii_lowercase()));
    if good {
        Ok(text)
    } else {
        Err(Error::field(
            "lang",
            "Choose a scan language: eng, deu, fra, nld, spa or ita.",
        ))
    }
}

/// Whether the ending of a receipt file is one the form allows.
pub fn allowed_receipt_file(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    crate::store::RECEIPT_RULES
        .extensions
        .contains(&extension.as_str())
}

/// Text of a picture or PDF through the `tesseract` program.
pub fn extract_text(bytes: &[u8], extension: &str, lang: &str) -> Result<String> {
    if !is_ocr_available() {
        return Err(Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "ocr_unavailable",
            "Receipt reading is not set up on this computer. Add the expense by hand, or ask the person who installed the program.",
        ));
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let ext: String = extension
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let ext = if ext.is_empty() {
        "img".to_owned()
    } else {
        ext
    };
    let path = std::env::temp_dir().join(format!(
        "twb-ocr-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
    ));
    std::fs::write(&path, bytes)?;
    let mut command = Command::new("tesseract");
    command
        .arg(&path)
        .arg("stdout")
        .arg("-l")
        .arg(lang)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut command);
    let output = command.output();
    let _ = std::fs::remove_file(&path);
    let output = output?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(Error::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "scan_failed",
            format!("Failed to scan receipt: {}", message.trim()),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Every amount in the text, with the words before it (`extract_amounts`).
pub fn extract_amounts(text: &str) -> Vec<AmountInfo> {
    let pattern = Regex::new(
        r"(?i)([A-Za-z \t]*?)[ \t]*([$€£¥]?)[ \t]*(\d{1,3}(?:[.,]\d{3})*[.,]\d{2})(?:[ \t]+([A-Z]{3})\b)?",
    )
    .expect("the amount pattern is fixed");
    let mut amounts = Vec::new();
    for capture in pattern.captures_iter(text) {
        let label = capture
            .get(1)
            .map(|m| m.as_str().trim().to_owned())
            .unwrap_or_default();
        let symbol = capture
            .get(2)
            .map(|m| m.as_str().to_owned())
            .unwrap_or_default();
        let mut number = capture
            .get(3)
            .map(|m| m.as_str().to_owned())
            .unwrap_or_default();
        let currency = capture
            .get(4)
            .map(|m| m.as_str().to_owned())
            .unwrap_or_default();
        if number.contains(',') && number.contains('.') {
            number = number.replace('.', "").replace(',', ".");
        } else if number.contains(',') {
            let parts: Vec<&str> = number.split(',').collect();
            if parts.len() == 2 && parts[1].len() == 2 {
                number = number.replace(',', ".");
            } else {
                number = number.replace(',', "");
            }
        }
        if let Ok(amount) = Dec4::parse(&number) {
            amounts.push(AmountInfo {
                amount,
                label,
                symbol,
                currency,
            });
        }
    }
    amounts
}

/// The currency of the text: its symbol first, else a common three-letter code, else EUR.
pub fn extract_currency(text: &str) -> String {
    for (symbol, code) in [
        ("$", "USD"),
        ("€", "EUR"),
        ("£", "GBP"),
        ("¥", "JPY"),
        ("₹", "INR"),
        ("Fr", "CHF"),
    ] {
        if text.contains(symbol) {
            return code.to_owned();
        }
    }
    let codes = Regex::new(r"\b([A-Z]{3})\b").expect("the currency pattern is fixed");
    let common = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "INR"];
    for found in codes.find_iter(text) {
        if common.contains(&found.as_str()) {
            return found.as_str().to_owned();
        }
    }
    "EUR".to_owned()
}

fn month_number(name: &str) -> Option<u32> {
    let key = name.get(..3)?.to_ascii_lowercase();
    Some(match key.as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    })
}

fn year_of(text: &str) -> Option<i32> {
    let mut year: i32 = text.parse().ok()?;
    if year < 100 {
        year += 2000;
    }
    Some(year)
}

/// The first date in the text (`extract_date`): YYYY-MM-DD, then DD/MM/YYYY (or MM/DD/YYYY),
/// then `DD Month YYYY`.
pub fn extract_date(text: &str) -> Option<Date> {
    let iso = Regex::new(r"\b(\d{4})[./\-](\d{1,2})[./\-](\d{1,2})\b").expect("fixed pattern");
    if let Some(c) = iso.captures(text)
        && let (Some(y), Some(m), Some(d)) = (
            c.get(1).and_then(|m| m.as_str().parse::<i32>().ok()),
            c.get(2).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(3).and_then(|m| m.as_str().parse::<u32>().ok()),
        )
        && let Ok(date) = Date::new(y, m, d)
    {
        return Some(date);
    }
    let numeric =
        Regex::new(r"\b(\d{1,2})[./\-](\d{1,2})[./\-](\d{2,4})\b").expect("fixed pattern");
    if let Some(c) = numeric.captures(text)
        && let (Some(a), Some(b), Some(y)) = (
            c.get(1).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(2).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(3).and_then(|m| year_of(m.as_str())),
        )
    {
        // Day first (European), then month first (American).
        if let Ok(date) = Date::new(y, b, a) {
            return Some(date);
        }
        if let Ok(date) = Date::new(y, a, b) {
            return Some(date);
        }
    }
    let named = Regex::new(
        r"(?i)\b(\d{1,2})\s+(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*\s+(\d{2,4})\b",
    )
    .expect("fixed pattern");
    if let Some(c) = named.captures(text)
        && let (Some(d), Some(month), Some(y)) = (
            c.get(1).and_then(|m| m.as_str().parse::<u32>().ok()),
            c.get(2).and_then(|m| month_number(m.as_str())),
            c.get(3).and_then(|m| year_of(m.as_str())),
        )
        && let Ok(date) = Date::new(y, month, d)
    {
        return Some(date);
    }
    None
}

/// Reads the vendor, amounts, date and currency of the text (`parse_receipt_data`).
pub fn parse_receipt_data(text: &str) -> ReceiptData {
    let lines: Vec<&str> = text.split('\n').collect();
    let vendor = lines
        .iter()
        .take(5)
        .map(|line| line.trim())
        .find(|line| line.chars().count() > 3)
        .map(str::to_owned);
    let mut total = None;
    let mut tax = None;
    let mut subtotal = None;
    let mut candidates: Vec<Dec4> = Vec::new();
    for info in extract_amounts(text) {
        let label = info.label.to_lowercase();
        if ["subtotal", "zwischensumme", "sous-total"]
            .iter()
            .any(|k| label.contains(k))
        {
            subtotal = Some(info.amount);
        } else if ["total", "gesamt", "suma", "totale"]
            .iter()
            .any(|k| label.contains(k))
        {
            total = Some(info.amount);
        } else if ["tax", "vat", "mwst", "iva", "tva"]
            .iter()
            .any(|k| label.contains(k))
        {
            tax = Some(info.amount);
        } else {
            candidates.push(info.amount);
        }
    }
    if total.is_none() {
        total = candidates.into_iter().max();
    }
    ReceiptData {
        vendor,
        date: extract_date(text),
        total,
        tax,
        subtotal,
        items: Vec::new(),
        currency: extract_currency(text),
        raw_text: text.to_owned(),
    }
}

/// What the expense form gets from a scanned receipt (`get_suggested_expense_data`).
pub fn get_suggested_expense_data(data: &ReceiptData) -> Suggestions {
    Suggestions {
        vendor: data.vendor.clone(),
        title: data.vendor.as_ref().map(|v| format!("Receipt from {v}")),
        amount: data.total,
        tax_amount: data.tax,
        expense_date: data.date,
        currency_code: Some(data.currency.clone()).filter(|c| !c.is_empty()),
    }
}

/// Text of a receipt picture with the `lang` given, then its data (`scan_receipt`).
pub fn scan_receipt(bytes: &[u8], extension: &str, lang: &str) -> Result<ReceiptData> {
    let lang = check_lang(lang)?;
    let text = extract_text(bytes, extension, &lang)?;
    Ok(parse_receipt_data(&text))
}

fn first_amount(patterns: &[&str], text: &str) -> Option<Dec4> {
    for pattern in patterns {
        let re = Regex::new(pattern).ok()?;
        for c in re.captures_iter(text) {
            if let Some(raw) = c.get(1) {
                let number = raw.as_str().replace(',', "");
                if let Ok(amount) = Dec4::parse(&number) {
                    return Some(amount);
                }
            }
        }
    }
    None
}

/// The text read with the richer rules of `EnhancedOCRService.scan_receipt_enhanced`.
pub fn parse_receipt_enhanced(text: &str) -> EnhancedReceipt {
    let lines: Vec<&str> = text
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let merchant = lines.first().and_then(|line| {
        let cleaned = Regex::new(r"[^\w\s&.-]")
            .expect("fixed pattern")
            .replace_all(line, "")
            .trim()
            .to_owned();
        if cleaned.chars().count() > 2 {
            Some(cleaned)
        } else {
            None
        }
    });
    let date_re = [
        r"\d{1,2}[/-]\d{1,2}[/-]\d{2,4}",
        r"\d{4}[/-]\d{1,2}[/-]\d{1,2}",
        r"\d{1,2}\s+\w{3,9}\s+\d{2,4}",
        r"\w{3,9}\s+\d{1,2},?\s+\d{4}",
    ]
    .iter()
    .find_map(|p| {
        Regex::new(&format!("(?i){p}"))
            .ok()?
            .find(text)
            .map(|m| m.as_str().to_owned())
    });
    let total_re =
        Regex::new(r"(?i)(?:TOTAL|AMOUNT|DUE)[:\s]+[$€£¥]?([\d,]+\.?\d*)").expect("fixed");
    let end_re = Regex::new(r"(?m)[$€£¥]([\d,]+\.?\d{2})\s*$").expect("fixed");
    let mut amounts: Vec<Dec4> = total_re
        .captures_iter(text)
        .chain(end_re.captures_iter(text))
        .filter_map(|c| {
            let raw = c.get(1)?.as_str().replace(',', "");
            Dec4::parse(&raw).ok()
        })
        .collect();
    amounts.sort();
    let total = amounts.last().copied();
    let tax = first_amount(
        &[
            r"(?i)TAX[:\s]+[$€£¥]?([\d,]+\.?\d*)",
            r"(?i)VAT[:\s]+[$€£¥]?([\d,]+\.?\d*)",
            r"(?i)SALES\s+TAX[:\s]+[$€£¥]?([\d,]+\.?\d*)",
        ],
        text,
    );
    let item_re = Regex::new(r"^(.+?)\s+[$€£¥]?([\d,]+\.\d{2})$").expect("fixed");
    let mut items = Vec::new();
    for line in lines {
        if let Some(c) = item_re.captures(line) {
            let description = c
                .get(1)
                .map(|m| m.as_str().trim().to_owned())
                .unwrap_or_default();
            let upper = description.to_uppercase();
            if ["TOTAL", "TAX", "SUB", "AMOUNT", "DUE", "VAT"]
                .iter()
                .any(|k| upper.contains(k))
            {
                continue;
            }
            if let Some(amount) = c
                .get(2)
                .and_then(|m| Dec4::parse(&m.as_str().replace(',', "")).ok())
            {
                items.push(ItemAmount {
                    description,
                    amount,
                });
            }
        }
    }
    let currency = {
        let symbols = [
            ("$", "USD"),
            ("€", "EUR"),
            ("£", "GBP"),
            ("¥", "JPY"),
            ("₹", "INR"),
        ];
        let by_symbol = symbols
            .iter()
            .find(|(s, _)| text.contains(s))
            .map(|(_, c)| (*c).to_owned());
        by_symbol.or_else(|| {
            Regex::new(r"(?i)\b(USD|EUR|GBP|JPY|INR|CAD|AUD)\b")
                .ok()?
                .captures(text)
                .and_then(|c| c.get(1).map(|m| m.as_str().to_ascii_uppercase()))
        })
    };
    let receipt_number = [
        r"(?i)RECEIPT[#:\s]+(\w+)",
        r"(?i)INVOICE[#:\s]+(\w+)",
        r"#\s*(\d{4,})",
        r"(?i)NO[.:\s]+(\d+)",
    ]
    .iter()
    .find_map(|p| {
        Regex::new(p)
            .ok()?
            .captures(text)
            .and_then(|c| c.get(1).map(|m| m.as_str().to_owned()))
    });
    let mut score: i64 = 0;
    if text.chars().count() > 50 {
        score += 1;
    }
    if ["$", "€", "£", "¥"].iter().any(|s| text.contains(s)) {
        score += 1;
    }
    if Regex::new(r"(?i)TOTAL|AMOUNT|DUE")
        .expect("fixed")
        .is_match(text)
    {
        score += 1;
    }
    if Regex::new(r"\d{1,2}[/-]\d{1,2}")
        .expect("fixed")
        .is_match(text)
    {
        score += 1;
    }
    if Regex::new(r"\d+\.\d{2}").expect("fixed").is_match(text) {
        score += 1;
    }
    let confidence = Dec4::from_int(score.min(5))
        .and_then(|s| s.div_to(Dec4::from_int(5)?, 2))
        .unwrap_or(Dec4::ZERO);
    EnhancedReceipt {
        raw_text: text.to_owned(),
        merchant,
        date: date_re,
        total,
        tax,
        items,
        currency,
        receipt_number,
        confidence,
    }
}

/// The richer reading of a picture (`scan_receipt_enhanced`).
pub fn scan_receipt_enhanced(bytes: &[u8], extension: &str, lang: &str) -> Result<EnhancedReceipt> {
    let lang = check_lang(lang)?;
    let text = extract_text(bytes, extension, &lang)?;
    if text.trim().is_empty() {
        return Err(Error::invalid("No text extracted from image"));
    }
    Ok(parse_receipt_enhanced(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Dec4 {
        Dec4::parse(s).unwrap()
    }

    fn day(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn receipt_text_gives_vendor_date_amounts_and_currency() {
        let text = "ACME STORE\n12 High Street\n\
                    Date: 2026-03-01\n\
                    Coffee 4.50\n\
                    Subtotal 10.00 EUR\n\
                    TAX 2.00\n\
                    TOTAL 12.50\n";
        let data = parse_receipt_data(text);
        assert_eq!(data.vendor.as_deref(), Some("ACME STORE"));
        assert_eq!(data.date, Some(day("2026-03-01")));
        assert_eq!(data.total, Some(d("12.50")));
        assert_eq!(data.tax, Some(d("2.00")));
        assert_eq!(data.subtotal, Some(d("10.00")));
        assert_eq!(data.currency, "EUR");
        let suggested = get_suggested_expense_data(&data);
        assert_eq!(suggested.title.as_deref(), Some("Receipt from ACME STORE"));
        assert_eq!(suggested.amount, Some(d("12.50")));
        assert_eq!(suggested.tax_amount, Some(d("2.00")));
        assert_eq!(suggested.expense_date, Some(day("2026-03-01")));
        assert_eq!(suggested.currency_code.as_deref(), Some("EUR"));
    }

    #[test]
    fn a_receipt_without_a_total_uses_the_largest_amount() {
        let data = parse_receipt_data("Shop\nCoffee 3.20\nCake 5.80\n€9,00");
        assert_eq!(data.total, Some(d("9")));
        assert_eq!(data.currency, "EUR");
        assert_eq!(data.date, None);
    }

    #[test]
    fn dates_in_three_ways_are_understood() {
        assert_eq!(extract_date("2026-03-01"), Some(day("2026-03-01")));
        assert_eq!(extract_date("01/03/2026"), Some(day("2026-03-01")));
        assert_eq!(extract_date("1 Mar 2026"), Some(day("2026-03-01")));
        assert_eq!(extract_date("25/12/26"), Some(day("2026-12-25")));
        assert_eq!(extract_date("no date here"), None);
    }

    #[test]
    fn currency_symbols_and_codes_are_understood() {
        assert_eq!(extract_currency("$12.00"), "USD");
        assert_eq!(extract_currency("Total 10 GBP"), "GBP");
        assert_eq!(extract_currency("12.00"), "EUR");
    }

    #[test]
    fn the_enhanced_reading_finds_merchant_items_and_number() {
        let text = "Corner Cafe\nDate 02/03/2026\nRECEIPT# 12345\n\
                    Tea 2.50\nCake 4.00\nVAT: 1.20\nTOTAL: €7.70\n";
        let data = parse_receipt_enhanced(text);
        assert_eq!(data.merchant.as_deref(), Some("Corner Cafe"));
        assert_eq!(data.date.as_deref(), Some("02/03/2026"));
        assert_eq!(data.total, Some(d("7.70")));
        assert_eq!(data.tax, Some(d("1.20")));
        assert_eq!(data.receipt_number.as_deref(), Some("12345"));
        assert_eq!(data.currency.as_deref(), Some("EUR"));
        assert_eq!(data.items.len(), 2);
        assert_eq!(data.confidence, d("1"));
    }

    #[test]
    fn scan_languages_are_checked() {
        assert_eq!(check_lang("").unwrap(), "eng");
        assert_eq!(check_lang("DEU").unwrap(), "deu");
        assert_eq!(check_lang("eng+deu").unwrap(), "eng+deu");
        assert!(check_lang("english; rm -rf").is_err());
    }
}
