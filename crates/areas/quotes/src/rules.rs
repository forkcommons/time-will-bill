//! The rules of a quote, as app/models/quote.py and app/utils/pdf_template_schema.py, on exact numbers.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::types::{
    FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef,
};
use twb_core::{Date, Dec4, Error, Reader, Result, currency_decimals};

/// draft, sent, accepted, rejected or expired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "QuoteStatus")]
pub enum Status {
    Draft,
    Sent,
    Accepted,
    Rejected,
    Expired,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Sent => "sent",
            Status::Accepted => "accepted",
            Status::Rejected => "rejected",
            Status::Expired => "expired",
        }
    }

    pub fn parse(text: &str) -> Result<Status> {
        Ok(match text.trim().to_ascii_lowercase().as_str() {
            "draft" => Status::Draft,
            "sent" => Status::Sent,
            "accepted" => Status::Accepted,
            "rejected" => Status::Rejected,
            "expired" => Status::Expired,
            _ => {
                return Err(Error::field(
                    "status",
                    "Choose draft, sent, accepted, rejected or expired.",
                ));
            }
        })
    }
}

impl ToSql for Status {
    fn to_sql(&self) -> twb_core::rusqlite::Result<ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl FromSql for Status {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        Status::parse(v.as_str()?).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// item, expense or good (issue #585).
pub const LINE_KINDS: [&str; 3] = ["item", "expense", "good"];

/// Unknown kinds become "item", as QuoteItem.__init__.
pub fn line_kind(text: Option<&str>) -> &'static str {
    match text.unwrap_or("").trim() {
        "expense" => "expense",
        "good" => "good",
        _ => "item",
    }
}

pub const DISCOUNT_TYPES: [&str; 2] = ["percentage", "fixed"];

/// A discount type from outside: only "percentage" and "fixed"; anything else is no discount.
pub fn discount_type(text: Option<&str>) -> Option<String> {
    match text.map(str::trim).unwrap_or("") {
        "percentage" => Some("percentage".to_owned()),
        "fixed" => Some("fixed".to_owned()),
        _ => None,
    }
}

/// Check the discount amount against its type. Returns the type to keep (`None` when not set).
pub fn check_discount(
    kind: Option<&str>,
    amount: Option<Dec4>,
) -> Result<(Option<String>, Option<Dec4>)> {
    let kind = discount_type(kind);
    let Some(kind) = kind else {
        return Ok((None, None));
    };
    let Some(amount) = amount else {
        return Ok((None, None));
    };
    if kind == "percentage" && (amount.is_negative() || amount > Dec4::from_int(100)?) {
        return Err(Error::field(
            "discount_amount",
            "Invalid discount amount format",
        ));
    }
    if kind == "fixed" && amount.is_negative() {
        return Err(Error::field(
            "discount_amount",
            "Invalid discount amount format",
        ));
    }
    Ok((Some(kind), Some(amount)))
}

/// Payment terms of the old screens.
pub const PAYMENT_TERMS: [&str; 7] = [
    "Due on Receipt",
    "Net 15",
    "Net 30",
    "Net 45",
    "Net 60",
    "Net 90",
    "2/10 Net 30",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    pub subtotal: Dec4,
    pub discount_value: Dec4,
    pub subtotal_after_discount: Dec4,
    pub tax_amount: Dec4,
    pub total_amount: Dec4,
}

/// The discount of a subtotal. Can't discount more than the subtotal.
pub fn discount_value(
    kind: Option<&str>,
    amount: Dec4,
    subtotal: Dec4,
    currency: &str,
) -> Result<Dec4> {
    let Some(kind) = kind else {
        return Ok(Dec4::ZERO);
    };
    if amount.is_zero() {
        return Ok(Dec4::ZERO);
    }
    let decimals = currency_decimals(currency);
    match kind {
        "percentage" => subtotal.percent(amount, decimals),
        "fixed" => Ok(if amount > subtotal { subtotal } else { amount }),
        _ => Ok(Dec4::ZERO),
    }
}

/// Calculate quote totals from items, applying discount if any (Quote.calculate_totals).
pub fn totals(
    items_total: Dec4,
    discount_type: Option<&str>,
    discount_amount: Dec4,
    tax_rate: Dec4,
    currency: &str,
) -> Result<Totals> {
    let decimals = currency_decimals(currency);
    let subtotal = items_total;
    let discount = discount_value(discount_type, discount_amount, subtotal, currency)?;
    let after = subtotal.sub(discount)?;
    let tax = after.percent(tax_rate, decimals)?;
    let total = after.add(tax)?;
    Ok(Totals {
        subtotal,
        discount_value: discount,
        subtotal_after_discount: after,
        tax_amount: tax,
        total_amount: total,
    })
}

/// The due date from payment terms, as Quote.calculate_due_date_from_payment_terms.
pub fn due_date_from_payment_terms(terms: Option<&str>, issue: Date) -> Option<Date> {
    let text = terms?.trim().to_ascii_uppercase();
    if text.is_empty() {
        return None;
    }
    if text.contains("DUE ON RECEIPT") || text.contains("IMMEDIATE") {
        return Some(issue);
    }
    // "Net 30" (also in "2/10 Net 30"): the number after NET.
    if let Some(pos) = text.find("NET") {
        let rest = text[pos + 3..].trim_start();
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty()
            && let Ok(days) = digits.parse::<i64>()
        {
            return Some(issue.add_days(days));
        }
    }
    // Fallback: the last number in the text.
    let mut last = String::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            current.push(c);
        } else if !current.is_empty() {
            last = std::mem::take(&mut current);
        }
    }
    if !current.is_empty() {
        last = current;
    }
    if !last.is_empty()
        && let Ok(days) = last.parse::<i64>()
    {
        return Some(issue.add_days(days));
    }
    None
}

pub fn is_expired(valid_until: Option<Date>, today: Date) -> bool {
    valid_until.is_some_and(|d| today > d)
}

/// Sent and not expired.
pub fn can_be_accepted(status: Status, valid_until: Option<Date>, today: Date) -> bool {
    status == Status::Sent && !is_expired(valid_until, today)
}

/// Draft quotes can be sent if approval is not required or already approved.
pub fn can_be_sent(status: Status, requires_approval: bool, approval_status: &str) -> bool {
    if status != Status::Draft {
        return false;
    }
    if !requires_approval {
        return true;
    }
    approval_status == "approved"
}

/// Paper an office uses for a currency: Letter for USD and CAD, else A4.
pub fn paper_for(currency_code: &str) -> &'static str {
    match currency_code.trim().to_ascii_uppercase().as_str() {
        "USD" | "CAD" => "Letter",
        _ => "A4",
    }
}

/// The standard page sizes with width and height in millimetres.
pub const PAGE_SIZES: [(&str, f64, f64); 6] = [
    ("A4", 210.0, 297.0),
    ("Letter", 216.0, 279.0),
    ("Legal", 216.0, 356.0),
    ("A3", 297.0, 420.0),
    ("A5", 148.0, 210.0),
    ("Tabloid", 279.0, 432.0),
];

pub fn valid_page_size(name: &str) -> bool {
    PAGE_SIZES.iter().any(|(n, ..)| *n == name)
}

/// A page size name, or A4 when it is not one of the six.
pub fn page_size(name: &str) -> &'static str {
    PAGE_SIZES
        .iter()
        .find(|(n, ..)| *n == name)
        .map(|(n, ..)| *n)
        .unwrap_or("A4")
}

/// Width and height in millimetres of a page size.
pub fn page_dimensions_mm(name: &str) -> (f64, f64) {
    PAGE_SIZES
        .iter()
        .find(|(n, ..)| *n == name)
        .map(|(_, w, h)| (*w, *h))
        .unwrap_or((210.0, 297.0))
}

/// Width and height in points (1 pt = 1/72 inch).
pub fn page_dimensions_points(name: &str) -> (f64, f64) {
    let (w, h) = page_dimensions_mm(name);
    (w / 25.4 * 72.0, h / 25.4 * 72.0)
}

/// One text field of the default quote PDF layout.
fn text_at(
    x: f64,
    y: f64,
    width: f64,
    text: &str,
    font: &str,
    size: f64,
    align: &str,
) -> serde_json::Value {
    serde_json::json!({
        "type": "text",
        "x": x,
        "y": y,
        "text": text,
        "width": width,
        "style": {"font": font, "size": size, "color": "#000000", "align": align},
    })
}

/// The default layout for quotes: the old invoice layout with the words and dates of a quote
/// (app/utils/pdf_template_schema.py get_default_template + get_default_quote_template).
pub fn default_quote_template(page_size: &str) -> serde_json::Value {
    let page_size = page_size_val(page_size);
    let (page_width_pt, page_height_pt) = page_dimensions_points(page_size);
    let margin_mm = 20.0;
    let margin_pt = (margin_mm / 25.4) * 72.0;
    let usable_width = page_width_pt - margin_pt * 2.0;
    let header_y = margin_pt;
    let client_y = header_y + 145.0;
    let table_y = client_y + 110.0;
    let totals_y = table_y + 120.0;
    let footer_y = totals_y + 60.0;
    let details_x = page_width_pt - margin_pt - 200.0;
    let totals_x = page_width_pt - margin_pt - 200.0;

    let mut elements = vec![
        text_at(
            margin_pt,
            header_y + 10.0,
            300.0,
            "QUOTE",
            "Helvetica-Bold",
            28.0,
            "left",
        ),
        text_at(
            margin_pt,
            header_y + 50.0,
            300.0,
            "{{ settings.company_name if settings.company_name else 'Your Company Name' }}",
            "Helvetica-Bold",
            12.0,
            "left",
        ),
        text_at(
            margin_pt,
            header_y + 70.0,
            300.0,
            "{{ settings.company_address if settings.company_address else '' }}",
            "Helvetica",
            10.0,
            "left",
        ),
    ];
    let details = [
        ("Quote #:", "{{ quote.display_number }}", header_y + 30.0),
        (
            "Date:",
            "{{ format_date(quote.issue_date) if quote.issue_date else '-' }}",
            header_y + 50.0,
        ),
        (
            "Valid until:",
            "{{ format_date(quote.due_date) if quote.due_date else '-' }}",
            header_y + 70.0,
        ),
    ];
    for (label, value, y) in details {
        elements.push(text_at(
            details_x,
            y,
            80.0,
            label,
            "Helvetica-Bold",
            9.0,
            "right",
        ));
        elements.push(text_at(
            details_x + 90.0,
            y,
            110.0,
            value,
            "Helvetica",
            9.0,
            "left",
        ));
    }
    elements.extend([
        text_at(
            margin_pt,
            client_y,
            300.0,
            "Prepared for:",
            "Helvetica-Bold",
            10.0,
            "left",
        ),
        text_at(
            margin_pt,
            client_y + 20.0,
            300.0,
            "{{ quote.client_name if quote.client_name else 'Client Name' }}",
            "Helvetica",
            10.0,
            "left",
        ),
        text_at(
            margin_pt,
            client_y + 40.0,
            300.0,
            "{{ quote.client_address if quote.client_address else '' }}",
            "Helvetica",
            10.0,
            "left",
        ),
        serde_json::json!({
            "type": "table",
            "x": margin_pt,
            "y": table_y,
            "width": usable_width,
            "columns": [
                {"header": "Description", "width": 250, "field": "description", "align": "left"},
                {"header": "Qty", "width": 70, "field": "quantity", "align": "center"},
                {"header": "Unit Price", "width": 110, "field": "unit_price", "align": "right"},
                {"header": "Total", "width": 110, "field": "total_amount", "align": "right"},
            ],
            "data": "{{ quote.all_line_items }}",
            "row_template": {
                "description": "{{ item.description }}",
                "quantity": "{{ item.quantity }}",
                "unit_price": "{{ format_money(item.unit_price) }}",
                "total_amount": "{{ format_money(item.total_amount) }}",
            },
            "style": {
                "headerBackground": "#f8f9fa",
                "headerTextColor": "#000000",
                "rowBackground": "#ffffff",
                "rowTextColor": "#000000",
            },
        }),
    ]);
    // Totals. The discount gets its own line, so that the amounts add up.
    let rows = [
        (
            "{{ 'Subtotal:' if quote.discount_value else '' }}",
            "{{ format_money(quote.subtotal) if quote.discount_value else '' }}",
            totals_y,
            false,
        ),
        (
            "{{ 'Discount:' if quote.discount_value else 'Subtotal:' }}",
            "{{ '-' ~ format_money(quote.discount_value) if quote.discount_value else format_money(quote.subtotal) }}",
            totals_y + 20.0,
            false,
        ),
        (
            "Tax:",
            "{{ format_money(quote.tax_amount) if quote.tax_amount else '0.00' }}",
            totals_y + 40.0,
            false,
        ),
        (
            "Total:",
            "{{ format_money(quote.total_amount) if quote.total_amount else '0.00' }}",
            totals_y + 65.0,
            true,
        ),
    ];
    for (label, value, y, bold) in rows {
        let (font, size) = if bold {
            ("Helvetica-Bold", 11.0)
        } else {
            ("Helvetica", 10.0)
        };
        elements.push(text_at(totals_x, y, 100.0, label, font, size, "right"));
        elements.push(text_at(
            totals_x + 110.0,
            y,
            90.0,
            value,
            font,
            size,
            "right",
        ));
    }
    if footer_y + 40.0 < page_height_pt - margin_pt {
        elements.push(text_at(
            margin_pt,
            footer_y,
            usable_width,
            "{{ [quote.notes, quote.terms] | select | join('\\n') }}",
            "Helvetica",
            9.0,
            "left",
        ));
    }
    serde_json::json!({
        "page": {"size": page_size, "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}},
        "elements": elements,
        "styles": {
            "default": {"font": "Helvetica", "size": 10, "color": "#000000"},
            "heading": {"font": "Helvetica-Bold", "size": 18, "color": "#000000"},
            "normal": {"font": "Helvetica", "size": 10, "color": "#000000"},
        },
    })
}

fn page_size_val(name: &str) -> &'static str {
    page_size(name)
}

/// Next quote number from the settings (`quote_prefix`, `quote_number_pattern`,
/// `quote_start_number`). Same tokens and width as the old invoice numbering.
pub fn next_quote_number_from(
    existing: &[String],
    pattern: &str,
    prefix: &str,
    start: i64,
    today: Date,
) -> String {
    let pattern = pattern.trim();
    let pattern = if pattern.is_empty() { "{SEQ}" } else { pattern };
    let prefix = prefix.trim();
    let filled = pattern
        .replace("{PREFIX}", prefix)
        .replace("{YYYY}", &today.format("%Y"))
        .replace("{YY}", &today.format("%y"))
        .replace("{MM}", &today.format("%m"))
        .replace("{DD}", &today.format("%d"));
    let width = filled.matches("{SEQ}").count().max(3);
    let (head, tail) = match filled.split_once("{SEQ}") {
        Some((h, t)) => (h.to_owned(), t.replace("{SEQ}", "")),
        None => (filled, String::new()),
    };
    let start = u64::try_from(start).unwrap_or(1).max(1);
    let seq_of = |number: &str| -> Option<u64> {
        let middle = number.strip_prefix(&head)?.strip_suffix(&tail)?;
        if middle.is_empty() || !middle.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        middle.parse().ok()
    };
    let next = existing
        .iter()
        .filter_map(|n| seq_of(n))
        .max()
        .map_or(start, |max| max.saturating_add(1).max(start));
    format!("{head}{next:0width$}{tail}")
}

pub fn next_quote_number(r: &Reader) -> Result<String> {
    let prefix: String = r.setting("quote_prefix")?;
    let pattern: String = r.setting("quote_number_pattern")?;
    let start: i64 = r.setting("quote_start_number")?;
    let today = r.today()?;
    // The probe is the part before {SEQ} with the tokens of today filled in.
    let materialized = {
        let p = if pattern.trim().is_empty() {
            "{SEQ}"
        } else {
            pattern.trim()
        };
        p.replace("{PREFIX}", prefix.trim())
            .replace("{YYYY}", &today.format("%Y"))
            .replace("{YY}", &today.format("%y"))
            .replace("{MM}", &today.format("%m"))
            .replace("{DD}", &today.format("%d"))
    };
    let probe = materialized
        .split_once("{SEQ}")
        .map(|(h, _)| h)
        .unwrap_or(&materialized);
    let mut q = r.prepare(
        "SELECT quote_number FROM quotes WHERE substr(quote_number, 1, length(?1)) = ?1 ORDER BY id",
    )?;
    let existing: Vec<String> = q
        .query_map([probe], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(next_quote_number_from(
        &existing, &pattern, &prefix, start, today,
    ))
}

/// Format a tax rate as the old `format_tax_rate`: up to four decimals, no trailing zeros.
pub fn format_tax_rate(rate: Dec4) -> String {
    let text = format!("{rate:.4}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Label for a quote line including expense/goods metadata (issue #585).
pub fn format_item_description(
    display_name: Option<&str>,
    description: Option<&str>,
    line_kind: Option<&str>,
    category: Option<&str>,
    sku: Option<&str>,
) -> String {
    let dn = display_name.filter(|s| !s.is_empty());
    let desc = description.unwrap_or("");
    let kind = line_kind.unwrap_or("item");
    let mut text = match dn {
        Some(name) => {
            if !desc.is_empty() && desc != name && desc != "-" {
                format!("{name} — {desc}")
            } else {
                name.to_owned()
            }
        }
        None => desc.to_owned(),
    };
    if kind == "expense"
        && let Some(cat) = category.filter(|s| !s.is_empty())
    {
        text = format!("{text} ({cat})");
    }
    if kind == "good"
        && let Some(s) = sku.filter(|s| !s.is_empty())
    {
        text = format!("{text} [SKU: {s}]");
    }
    text
}

/// Parse a whole number of days for a template default.
pub fn valid_until_days(value: Option<i64>) -> i64 {
    match value {
        Some(v) if v > 0 => v,
        _ => 30,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Dec4 {
        Dec4::parse(text).unwrap()
    }

    #[test]
    fn totals_apply_the_discount_and_tax_in_the_old_order() {
        // 1000 + 500 = 1500; 10% discount = 150; after = 1350; 20% tax = 270; total = 1620.
        let t = totals(dec("1500"), Some("percentage"), dec("10"), dec("20"), "EUR").unwrap();
        assert_eq!(t.subtotal, dec("1500"));
        assert_eq!(t.discount_value, dec("150"));
        assert_eq!(t.subtotal_after_discount, dec("1350"));
        assert_eq!(t.tax_amount, dec("270"));
        assert_eq!(t.total_amount, dec("1620"));
        // A fixed discount cannot be more than the subtotal.
        let f = totals(dec("100"), Some("fixed"), dec("250"), dec("0"), "EUR").unwrap();
        assert_eq!(f.discount_value, dec("100"));
        assert_eq!(f.total_amount, dec("0"));
        // No discount.
        let n = totals(dec("99.99"), None, dec("50"), dec("21"), "EUR").unwrap();
        assert_eq!(n.discount_value, dec("0"));
        assert_eq!(n.tax_amount, dec("21"));
        assert_eq!(n.total_amount, dec("120.99"));
    }

    #[test]
    fn rounding_is_half_up_to_the_currency_decimals() {
        // 2.675 * 1 at 10% -> 0.27 (half up), not 0.2675.
        let t = totals(dec("2.675"), None, dec("0"), dec("10"), "EUR").unwrap();
        assert_eq!(t.tax_amount, dec("0.27"));
        // JPY has no decimals.
        let j = totals(dec("100"), None, dec("0"), dec("10"), "JPY").unwrap();
        assert_eq!(j.tax_amount, dec("10"));
    }

    #[test]
    fn due_dates_follow_the_payment_terms() {
        let day = Date::parse("2026-03-04").unwrap();
        assert_eq!(
            due_date_from_payment_terms(Some("Due on Receipt"), day),
            Some(day)
        );
        assert_eq!(
            due_date_from_payment_terms(Some("Net 30"), day),
            Some(day.add_days(30))
        );
        assert_eq!(
            due_date_from_payment_terms(Some("2/10 Net 30"), day),
            Some(day.add_days(30))
        );
        assert_eq!(
            due_date_from_payment_terms(Some("within 15 days"), day),
            Some(day.add_days(15))
        );
        assert_eq!(due_date_from_payment_terms(Some("on delivery"), day), None);
        assert_eq!(due_date_from_payment_terms(None, day), None);
    }

    #[test]
    fn approval_and_expiry_rules_match_the_old_model() {
        let day = Date::parse("2026-03-04").unwrap();
        assert!(can_be_sent(Status::Draft, false, "not_required"));
        assert!(!can_be_sent(Status::Draft, true, "not_required"));
        assert!(can_be_sent(Status::Draft, true, "approved"));
        assert!(!can_be_sent(Status::Sent, false, "not_required"));
        assert!(can_be_accepted(Status::Sent, None, day));
        assert!(can_be_accepted(
            Status::Sent,
            Some(Date::parse("2026-03-04").unwrap()),
            day
        ));
        assert!(!can_be_accepted(
            Status::Sent,
            Some(Date::parse("2026-03-03").unwrap()),
            day
        ));
        assert!(!is_expired(None, day));
        assert!(is_expired(Some(Date::parse("2026-03-03").unwrap()), day));
    }

    #[test]
    fn the_quote_number_follows_the_pattern_and_start_number() {
        let day = Date::parse("2026-03-04").unwrap();
        assert_eq!(
            next_quote_number_from(&[], "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}", "QUO", 1, day),
            "QUO-20260304-001"
        );
        let have = ["QUO-20260304-001", "QUO-20260304-007", "QUO-20260303-099"].map(String::from);
        assert_eq!(
            next_quote_number_from(&have, "{PREFIX}-{YYYY}{MM}{DD}-{SEQ}", "QUO", 1, day),
            "QUO-20260304-008"
        );
        assert_eq!(next_quote_number_from(&[], "{SEQ}", "QUO", 50, day), "050");
    }

    #[test]
    fn the_default_quote_template_has_the_quote_words() {
        let t = default_quote_template("A4");
        assert_eq!(t["page"]["size"], "A4");
        let texts: Vec<String> = t["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["text"].as_str().map(str::to_owned))
            .collect();
        assert!(texts.iter().any(|x| x == "QUOTE"));
        assert!(texts.iter().any(|x| x == "Quote #:"));
        assert!(texts.iter().any(|x| x == "Prepared for:"));
        assert!(texts.iter().any(|x| x == "Valid until:"));
        assert!(!texts.iter().any(|x| x == "INVOICE"));
        // The table data asks for the quote lines.
        let table = t["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["type"] == "table")
            .unwrap();
        assert_eq!(table["data"], "{{ quote.all_line_items }}");
        // A5 is narrower, so the details move left.
        let a5 = default_quote_template("A5");
        assert_eq!(a5["page"]["size"], "A5");
    }

    #[test]
    fn a_line_description_shows_expense_and_good_metadata() {
        assert_eq!(
            format_item_description(
                Some("Hotel"),
                Some("Three nights"),
                Some("expense"),
                Some("travel"),
                None
            ),
            "Hotel — Three nights (travel)"
        );
        assert_eq!(
            format_item_description(Some("Cable"), Some("-"), Some("good"), None, Some("SKU-1")),
            "Cable [SKU: SKU-1]"
        );
        assert_eq!(
            format_item_description(None, Some("-"), Some("expense"), Some("meals"), None),
            "- (meals)"
        );
    }
}
