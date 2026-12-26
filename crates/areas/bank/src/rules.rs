//! Reading bank statements (CSV and CAMT.053) and the score of a suggested invoice match.
//! The old program: `app/services/bank_reconciliation_service.py`.

use regex::Regex;
// chrono is used for the flexible statement date formats.
use serde::Serialize;
use ts_rs::TS;
use twb_core::{Date, Dec4, Error, Result};

/// `DEFAULT_AMOUNT_TOLERANCE`: five cents in either direction.
pub fn default_tolerance() -> Dec4 {
    Dec4::parse("0.05").expect("the default tolerance is fixed")
}

pub fn abs(value: Dec4) -> Dec4 {
    Dec4::from_raw(value.raw().saturating_abs())
}

pub fn neg(value: Dec4) -> Dec4 {
    Dec4::from_raw(value.raw().saturating_neg())
}

/// One bank line before it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRow {
    pub account_label: Option<String>,
    pub booking_date: Date,
    pub amount: Dec4,
    pub currency: String,
    pub counterparty: Option<String>,
    pub reference: Option<String>,
    pub raw_payload: Option<serde_json::Value>,
}

/// The old `_map_csv_headers`: the original header of each known column.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CsvHeaders {
    pub date: Option<String>,
    pub amount: Option<String>,
    pub reference: Option<String>,
    pub counterparty: Option<String>,
    pub currency: Option<String>,
}

const DATE_ALIASES: &[&str] = &[
    "date",
    "booking_date",
    "bookingdate",
    "value_date",
    "valuedate",
    "bookgdt",
];
const AMOUNT_ALIASES: &[&str] = &["amount", "amt", "value", "sum"];
const REFERENCE_ALIASES: &[&str] = &[
    "reference",
    "ref",
    "remittance",
    "description",
    "narration",
    "memo",
];
const COUNTERPARTY_ALIASES: &[&str] = &[
    "counterparty",
    "name",
    "payer",
    "payee",
    "counterpart",
    "party",
];
const CURRENCY_ALIASES: &[&str] = &["currency", "ccy", "curr"];

fn normalize_header(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn map_csv_headers(fieldnames: &[String]) -> CsvHeaders {
    let normalized: Vec<String> = fieldnames.iter().map(|f| normalize_header(f)).collect();
    let pick = |aliases: &[&str]| -> Option<String> {
        for (index, norm) in normalized.iter().enumerate() {
            if aliases.contains(&norm.as_str()) {
                return fieldnames.get(index).cloned();
            }
        }
        None
    };
    CsvHeaders {
        date: pick(DATE_ALIASES),
        amount: pick(AMOUNT_ALIASES),
        reference: pick(REFERENCE_ALIASES),
        counterparty: pick(COUNTERPARTY_ALIASES),
        currency: pick(CURRENCY_ALIASES),
    }
}

/// Text of the uploaded statement: UTF-8 with or without a mark, else Latin-1 (as the old program).
pub fn decode_statement(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// The old route looked at the name and the first lines to tell XML from CSV.
pub fn is_camt053(filename: &str, content: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    let head: String = content.chars().take(500).collect();
    lower.ends_with(".xml")
        || content.trim_start().starts_with("<?xml")
        || head.contains("<Document")
}

/// The old `_parse_date`: `%Y-%m-%d`, `%d/%m/%Y`, `%d-%m-%Y`, `%m/%d/%Y`, `%Y%m%d`, then ISO.
pub fn parse_date(value: &str) -> Option<Date> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    let count = text.chars().count();
    let head: String = if count >= 8 {
        text.chars().take(10).collect()
    } else {
        text.to_owned()
    };
    for format in ["%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y", "%m/%d/%Y", "%Y%m%d"] {
        if let Ok(date) = chrono::NaiveDate::parse_from_str(&head, format) {
            return Some(Date::from_chrono(date));
        }
    }
    Date::parse(&head).ok()
}

/// The old `_parse_amount`: spaces out, comma as decimal mark, one dot kept.
pub fn parse_amount(value: &str) -> Option<Dec4> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut text = trimmed.replace(' ', "").replace(',', ".");
    let dots = text.matches('.').count();
    if dots > 1 {
        // Keep the last dot (cents); the earlier ones are thousands.
        let last = text.rfind('.')?;
        let (before, after) = text.split_at(last);
        text = format!("{}{}", before.replace('.', ""), after);
    }
    Dec4::parse(&text).ok()
}

/// The old `parse_csv`: flexible headers, date and amount decide if a row is a bank line.
pub fn parse_csv(content: &str, account_label: Option<&str>) -> Result<Vec<ParsedRow>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .delimiter(b',')
        .from_reader(content.as_bytes());
    let headers = reader
        .headers()
        .map_err(|_| Error::invalid("The CSV file cannot be read."))?
        .clone();
    if headers.is_empty() {
        return Ok(Vec::new());
    }
    let names: Vec<String> = headers.iter().map(str::to_owned).collect();
    let mapped = map_csv_headers(&names);
    let index_of = |header: &Option<String>| -> Option<usize> {
        header
            .as_ref()
            .and_then(|name| names.iter().position(|h| h == name))
    };
    let (di, ai, ri, ci, cui) = (
        index_of(&mapped.date),
        index_of(&mapped.amount),
        index_of(&mapped.reference),
        index_of(&mapped.counterparty),
        index_of(&mapped.currency),
    );
    let at = |record: &csv::StringRecord, index: Option<usize>| -> Option<String> {
        index.and_then(|i| record.get(i)).map(str::to_owned)
    };
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|_| Error::invalid("The CSV file cannot be read."))?;
        let booking = at(&record, di).as_deref().and_then(parse_date);
        let amount = at(&record, ai).as_deref().and_then(parse_amount);
        let (Some(booking_date), Some(amount)) = (booking, amount) else {
            continue;
        };
        let reference = at(&record, ri)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let counterparty = at(&record, ci)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let mut currency = at(&record, cui)
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "EUR".to_owned());
        if currency.chars().count() != 3 {
            currency = "EUR".to_owned();
        }
        let mut payload = serde_json::Map::new();
        for (position, name) in names.iter().enumerate() {
            let value = record.get(position).unwrap_or("");
            payload.insert(name.clone(), serde_json::Value::String(value.to_owned()));
        }
        rows.push(ParsedRow {
            account_label: account_label.map(str::to_owned),
            booking_date,
            amount,
            currency,
            counterparty,
            reference,
            raw_payload: Some(serde_json::Value::Object(payload)),
        });
    }
    Ok(rows)
}

const CAMT_DATE_TAGS: &[&str] = &["BookgDt", "ValDt"];
const CAMT_REF_TAGS: &[&str] = &["EndToEndId", "AcctSvcrRef", "TxId", "MndtId", "Ref"];

fn local_name<'a>(node: roxmltree::Node<'a, 'a>) -> &'a str {
    node.tag_name().name()
}

fn node_text<'a>(node: roxmltree::Node<'a, 'a>) -> Option<&'a str> {
    node.text().map(str::trim).filter(|s| !s.is_empty())
}

/// The old `parse_camt053`: every `Ntry` in the document, credit or debit, with its references.
pub fn parse_camt053(
    content: &str,
    account_label: Option<&str>,
    today: Date,
) -> Result<Vec<ParsedRow>> {
    let document =
        roxmltree::Document::parse(content).map_err(|_| Error::invalid("Invalid CAMT.053 XML"))?;
    let mut rows = Vec::new();
    for ntry in document
        .descendants()
        .filter(|n| n.is_element() && local_name(*n) == "Ntry")
    {
        let mut amount_text: Option<(String, Option<String>)> = None;
        let mut cdt_dbt = "CRDT".to_owned();
        let mut booking: Option<Date> = None;
        let mut references: Vec<String> = Vec::new();
        let mut counterparty: Option<String> = None;

        for node in ntry.descendants().filter(|n| n.is_element()) {
            let local = local_name(node);
            if local == "Amt" && amount_text.is_none() {
                if let Some(text) = node_text(node) {
                    let currency = node.attribute("Ccy").map(str::to_owned);
                    amount_text = Some((text.to_owned(), currency));
                }
            } else if local == "CdtDbtInd" {
                if let Some(text) = node_text(node) {
                    cdt_dbt = text.to_ascii_uppercase();
                }
            } else if CAMT_DATE_TAGS.contains(&local) {
                let dt = node
                    .descendants()
                    .filter(|sub| sub.is_element() && local_name(*sub) == "Dt")
                    .find_map(node_text);
                if let Some(text) = dt
                    && let Some(date) = parse_date(text)
                {
                    booking = Some(date);
                }
            } else if CAMT_REF_TAGS.contains(&local) {
                if let Some(text) = node_text(node) {
                    references.push(text.to_owned());
                }
            } else if local == "Nm"
                && counterparty.is_none()
                && let Some(text) = node_text(node)
            {
                counterparty = Some(text.to_owned());
            }
        }
        let Some((raw_amount, ccy)) = amount_text else {
            continue;
        };
        let cleaned = raw_amount.trim().replace(',', "");
        let Ok(parsed) = Dec4::parse(&cleaned) else {
            continue;
        };
        let mut currency = ccy
            .map(|c| c.trim().to_ascii_uppercase())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| "EUR".to_owned());
        if currency.chars().count() != 3 {
            currency = "EUR".to_owned();
        }
        let amount = if cdt_dbt == "DBIT" || cdt_dbt == "DEBIT" {
            neg(abs(parsed))
        } else {
            abs(parsed)
        };
        let booking_date = booking.unwrap_or(today);
        let reference = if references.is_empty() {
            None
        } else {
            Some(references.join(" ").chars().take(255).collect())
        };
        rows.push(ParsedRow {
            account_label: account_label.map(str::to_owned),
            booking_date,
            amount,
            currency,
            counterparty,
            reference,
            raw_payload: Some(serde_json::json!({"source": "camt053", "cdt_dbt": cdt_dbt})),
        });
    }
    Ok(rows)
}

/// An open bill the old `suggest_matches` looks at.
#[derive(Debug, Clone)]
pub struct InvoiceCandidate {
    pub invoice_id: i64,
    pub invoice_number: String,
    pub client_name: String,
    pub total_amount: Dec4,
    pub outstanding_amount: Dec4,
    pub currency: String,
}

/// One suggested bill, as the queue shows it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct MatchSuggestion {
    pub invoice_id: i64,
    pub invoice_number: String,
    pub client_name: String,
    pub total_amount: Dec4,
    pub outstanding_amount: Dec4,
    pub currency: String,
    pub score: Dec4,
}

/// The old `suggest_matches`: open bills whose total or open amount is within the tolerance of the
/// bank line, scored by the invoice number in the reference or counterparty and by closeness.
pub fn suggest_matches(
    candidates: &[InvoiceCandidate],
    amount: Dec4,
    reference: Option<&str>,
    counterparty: Option<&str>,
    tolerance: Dec4,
    limit: usize,
) -> Vec<MatchSuggestion> {
    let amount = abs(amount);
    let low = amount.sub(tolerance).unwrap_or(Dec4::MIN);
    let high = amount.add(tolerance).unwrap_or(Dec4::MAX);
    let haystack =
        format!("{} {}", reference.unwrap_or(""), counterparty.unwrap_or("")).to_lowercase();
    let tokens: Vec<&str> = Regex::new(r"\W+")
        .expect("the word splitter is fixed")
        .split(&haystack)
        .filter(|t| t.chars().count() >= 4)
        .collect();
    let mut scored: Vec<(Dec4, &InvoiceCandidate)> = Vec::new();
    for invoice in candidates {
        if invoice.outstanding_amount <= Dec4::ZERO {
            continue;
        }
        let targets = [invoice.outstanding_amount, invoice.total_amount];
        let in_range = targets.iter().any(|target| {
            let target = abs(*target);
            target >= low && target <= high
        });
        if !in_range {
            continue;
        }
        let mut score = Dec4::from_int(1).expect("one");
        let number = invoice.invoice_number.to_lowercase();
        if !number.is_empty() && haystack.contains(&number) {
            score = score.add(Dec4::from_int(5).expect("five")).unwrap_or(score);
        } else if !number.is_empty() && tokens.iter().any(|token| number.contains(token)) {
            score = score
                .add(Dec4::from_int(3).expect("three"))
                .unwrap_or(score);
        }
        let best_diff = targets
            .iter()
            .map(|target| abs(abs(*target).sub(amount).unwrap_or(Dec4::MAX)))
            .min()
            .unwrap_or(Dec4::MAX);
        let one = Dec4::from_int(1).expect("one");
        let closeness = if best_diff >= one {
            Dec4::ZERO
        } else {
            one.sub(best_diff).unwrap_or(Dec4::ZERO)
        };
        score = score.add(closeness).unwrap_or(score);
        scored.push((score.round_to(2).unwrap_or(score), invoice));
    }
    scored.sort_by(|a, b| {
        b.0.raw()
            .cmp(&a.0.raw())
            .then_with(|| a.1.invoice_id.cmp(&b.1.invoice_id))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(score, invoice)| MatchSuggestion {
            invoice_id: invoice.invoice_id,
            invoice_number: invoice.invoice_number.clone(),
            client_name: invoice.client_name.clone(),
            total_amount: invoice.total_amount,
            outstanding_amount: invoice.outstanding_amount,
            currency: invoice.currency.clone(),
            score,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_found_by_any_known_alias() {
        let headers: Vec<String> = ["Booking Date", "Value", "Memo", "Payee", "CCY"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mapped = map_csv_headers(&headers);
        assert_eq!(mapped.date.as_deref(), Some("Booking Date"));
        assert_eq!(mapped.amount.as_deref(), Some("Value"));
        assert_eq!(mapped.reference.as_deref(), Some("Memo"));
        assert_eq!(mapped.counterparty.as_deref(), Some("Payee"));
        assert_eq!(mapped.currency.as_deref(), Some("CCY"));
    }

    #[test]
    fn dates_and_amounts_are_read_in_the_old_formats() {
        for text in [
            "2026-03-04",
            "04/03/2026",
            "04-03-2026",
            "20260304",
            "2026-03-04T12:30:00",
        ] {
            let day = parse_date(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(day.year(), 2026, "{text}");
            assert_eq!(day.month(), 3, "{text}");
            assert_eq!(day.day(), 4, "{text}");
        }
        // Day comes before month, as the old parser tried it first.
        assert_eq!(
            parse_date("03/04/2026").unwrap(),
            Date::parse("2026-04-03").unwrap()
        );
        assert!(parse_date("not a date").is_none());
        assert!(parse_date("").is_none());
        assert_eq!(
            parse_amount("1 234,56").unwrap(),
            Dec4::parse("1234.56").unwrap()
        );
        assert_eq!(parse_amount("12.50").unwrap(), Dec4::parse("12.5").unwrap());
        assert_eq!(parse_amount("  "), None);
        assert_eq!(parse_amount("abc"), None);
    }

    #[test]
    fn a_csv_line_needs_a_date_and_an_amount() {
        let rows = parse_csv("date;amount;reference\n2026-03-04;12,50;INV-1\n", None);
        // Semicolon is not the delimiter of the old program.
        assert!(rows.unwrap().is_empty());

        let rows = parse_csv(
            "booking_date,amt,ref,name,ccy\n2026-03-04,\"1.234,56\",INV-1,Acme,eur\n2026-03-05,,none,None,EUR\n",
            Some("Main"),
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].booking_date, Date::parse("2026-03-04").unwrap());
        assert_eq!(rows[0].amount, Dec4::parse("1234.56").unwrap());
        assert_eq!(rows[0].currency, "EUR");
        assert_eq!(rows[0].reference.as_deref(), Some("INV-1"));
        assert_eq!(rows[0].counterparty.as_deref(), Some("Acme"));
        assert_eq!(rows[0].account_label.as_deref(), Some("Main"));
        assert!(rows[0].raw_payload.is_some());
    }

    #[test]
    fn a_debit_entry_is_negative_and_dates_fall_back_to_today() {
        let xml = r#"<?xml version="1.0"?>
        <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.02">
          <BkToCstmrStmt><Stmt><Ntry>
            <Amt Ccy="usd">100.25</Amt>
            <CdtDbtInd> DBIT </CdtDbtInd>
            <BookgDt><Dt>2026-03-02</Dt></BookgDt>
            <NtryDtls><TxDtls><Refs>
              <EndToEndId>E2E</EndToEndId><AcctSvcrRef>ASR</AcctSvcrRef><TxId>TX</TxId>
            </Refs><RltdPties><Dbtr><Nm>Acme Ltd</Nm></Dbtr></RltdPties></TxDtls></NtryDtls>
          </Ntry>
          <Ntry>
            <Amt Ccy="EUR">50.00</Amt>
            <CdtDbtInd>CRDT</CdtDbtInd>
            <ValDt><Dt>2026-02-20</Dt></ValDt>
          </Ntry>
          </Stmt></BkToCstmrStmt>
        </Document>"#;
        let today = Date::parse("2026-03-04").unwrap();
        let rows = parse_camt053(xml, Some("Ops"), today).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].amount, Dec4::parse("-100.25").unwrap());
        assert_eq!(rows[0].currency, "USD");
        assert_eq!(rows[0].booking_date, Date::parse("2026-03-02").unwrap());
        assert_eq!(rows[0].reference.as_deref(), Some("E2E ASR TX"));
        assert_eq!(rows[0].counterparty.as_deref(), Some("Acme Ltd"));
        assert_eq!(rows[0].raw_payload.as_ref().unwrap()["cdt_dbt"], "DBIT");
        assert_eq!(rows[1].amount, Dec4::parse("50").unwrap());
        assert_eq!(rows[1].booking_date, Date::parse("2026-02-20").unwrap());
        assert_eq!(rows[1].reference, None);
    }

    #[test]
    fn bad_xml_is_refused() {
        let today = Date::parse("2026-03-04").unwrap();
        let error = parse_camt053("<Document><Ntry>", None, today).unwrap_err();
        assert_eq!(error.status, twb_core::axum::http::StatusCode::BAD_REQUEST);
        assert!(error.message.contains("Invalid CAMT.053 XML"));
    }

    #[test]
    fn scores_prefer_the_invoice_number_in_the_reference_then_the_closer_amount() {
        let d = |s: &str| Dec4::parse(s).unwrap();
        let candidates = vec![
            InvoiceCandidate {
                invoice_id: 1,
                invoice_number: "INV-100".into(),
                client_name: "Acme".into(),
                total_amount: d("100"),
                outstanding_amount: d("100"),
                currency: "EUR".into(),
            },
            InvoiceCandidate {
                invoice_id: 2,
                invoice_number: "INV-101".into(),
                client_name: "Bolt".into(),
                total_amount: d("100.05"),
                outstanding_amount: d("100.05"),
                currency: "EUR".into(),
            },
            InvoiceCandidate {
                invoice_id: 3,
                invoice_number: "INV-999".into(),
                client_name: "Far".into(),
                total_amount: d("200"),
                outstanding_amount: d("200"),
                currency: "EUR".into(),
            },
        ];
        let found = suggest_matches(
            &candidates,
            d("100"),
            Some("payment INV-100"),
            None,
            default_tolerance(),
            10,
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].invoice_id, 1);
        assert_eq!(found[0].score, d("7"));
        assert_eq!(found[1].invoice_id, 2);
        assert_eq!(found[1].score, d("1.95"));
    }
}
