//! The rules of payments: statuses, methods, the gateway fee and net amount, Stripe's smallest
//! units, and the receipt mail. Old: `app/models/payments.py`, `app/utils/i18n_helpers.py`,
//! `app/utils/stripe_integration.py`, `app/services/payment_service.py`.

use twb_core::{Dec4, Error, Result};

/// The statuses a payment can have.
pub const STATUSES: [&str; 4] = ["completed", "pending", "failed", "refunded"];

/// The methods the old forms offered.
pub const METHODS: [&str; 9] = [
    "bank_transfer",
    "cash",
    "check",
    "credit_card",
    "debit_card",
    "paypal",
    "stripe",
    "wire_transfer",
    "other",
];

/// A payment status from input: one of completed, pending, failed, refunded.
pub fn parse_status(text: &str) -> Result<String> {
    let value = text.trim();
    if STATUSES.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::field(
            "status",
            "Choose completed, pending, failed or refunded.",
        ))
    }
}

pub fn status_display(status: &str) -> String {
    match status {
        "unpaid" => "Unpaid".into(),
        "partially_paid" => "Partially Paid".into(),
        "fully_paid" => "Fully Paid".into(),
        "overpaid" => "Overpaid".into(),
        other => title_words(other),
    }
}

pub fn statuses() -> Vec<(&'static str, String)> {
    ["unpaid", "partially_paid", "fully_paid", "overpaid"]
        .into_iter()
        .map(|s| (s, status_display(s)))
        .collect()
}

pub fn method_display(method: &str) -> String {
    match method {
        "cash" => "Cash".into(),
        "check" => "Check".into(),
        "bank_transfer" => "Bank Transfer".into(),
        "credit_card" => "Credit Card".into(),
        "debit_card" => "Debit Card".into(),
        "paypal" => "PayPal".into(),
        "stripe" => "Stripe".into(),
        "company_card" => "Company Card".into(),
        "other" => "Other".into(),
        other => title_words(other),
    }
}

pub fn methods() -> Vec<(&'static str, String)> {
    [
        "cash",
        "check",
        "bank_transfer",
        "credit_card",
        "debit_card",
        "paypal",
        "stripe",
        "company_card",
        "other",
    ]
    .into_iter()
    .map(|m| (m, method_display(m)))
    .collect()
}

fn title_words(text: &str) -> String {
    text.replace('_', " ")
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A payment status from the completed payments of a bill.
pub fn payment_percentage(paid: Dec4, total: Dec4) -> Result<Dec4> {
    if total.is_zero() {
        return Ok(Dec4::ZERO);
    }
    paid.percent_of(total, 2)
}

/// The net amount after the gateway fee (`Payment.calculate_net_amount`).
pub fn net_amount(amount: Dec4, gateway_fee: Option<Dec4>) -> Result<Dec4> {
    match gateway_fee {
        Some(fee) if !fee.is_zero() => amount.sub(fee),
        _ => Ok(amount),
    }
}

/// What a payment status says about the bill (`Invoice.update_payment_status`).
pub fn payment_status_of(paid: Dec4, total: Dec4) -> &'static str {
    if paid.is_zero() {
        "unpaid"
    } else if paid > total {
        "overpaid"
    } else if paid == total {
        "fully_paid"
    } else {
        "partially_paid"
    }
}

// ---------------------------------------------------------------------------------------------
// Stripe amounts
// ---------------------------------------------------------------------------------------------

const ZERO_DECIMAL: [&str; 15] = [
    "BIF", "CLP", "DJF", "GNF", "JPY", "KMF", "KRW", "MGA", "PYG", "RWF", "VND", "VUV", "XAF",
    "XOF", "XPF",
];
const THREE_DECIMAL: [&str; 5] = ["BHD", "JOD", "KWD", "OMR", "TND"];

pub fn minor_unit_factor(currency: &str) -> i64 {
    let code = currency.to_uppercase();
    if ZERO_DECIMAL.contains(&code.as_str()) {
        1
    } else if THREE_DECIMAL.contains(&code.as_str()) {
        1000
    } else {
        100
    }
}

/// Major units to Stripe's integer amount, rounded half up.
pub fn to_stripe_amount(amount: Dec4, currency: &str) -> Result<i64> {
    let factor = Dec4::from_int(minor_unit_factor(currency))?;
    let scaled = amount.mul_round(factor, 0)?;
    Ok(scaled.raw() / Dec4::SCALE)
}

/// Stripe's integer amount back to major units.
pub fn from_stripe_amount(minor: i64, currency: &str) -> Result<Dec4> {
    let factor = minor_unit_factor(currency);
    let raw = i128::from(minor) * i128::from(Dec4::SCALE);
    let value = raw / i128::from(factor);
    let extra = raw % i128::from(factor);
    let bump = extra.unsigned_abs() * 2 >= factor as u128;
    let rounded = if bump {
        value + if raw < 0 { -1 } else { 1 }
    } else {
        value
    };
    i64::try_from(rounded)
        .map(Dec4::from_raw)
        .map_err(|_| Error::invalid("This number is too large."))
}

// ---------------------------------------------------------------------------------------------
// Receipt mail
// ---------------------------------------------------------------------------------------------

fn esc_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The receipt mail in the shape of the old `email/payment_receipt.html`.
pub struct Receipt {
    pub client_name: String,
    pub invoice_number: String,
    pub amount: String,
    pub currency: String,
    pub payment_date: String,
    pub payment_method: String,
    pub reference: String,
}

pub fn receipt_html(receipt: &Receipt) -> (String, String) {
    let name = if receipt.client_name.trim().is_empty() {
        "Valued Customer"
    } else {
        receipt.client_name.as_str()
    };
    let method_row = if receipt.payment_method.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"row\"><span class=\"label\">Payment Method</span><span class=\"value\">{}</span></div>",
            esc_html(&receipt.payment_method)
        )
    };
    let reference_row = if receipt.reference.trim().is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"row\"><span class=\"label\">Reference</span><span class=\"value\">{}</span></div>",
            esc_html(&receipt.reference)
        )
    };
    let text = format!(
        "Payment Received\n\nDear {name},\n\nWe have received your payment of {} {} for invoice {} on {}.\n\nThank you for your business!",
        receipt.currency, receipt.amount, receipt.invoice_number, receipt.payment_date
    );
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><style>\
body{{font-family:Arial,sans-serif;line-height:1.6;color:#333;max-width:600px;margin:0 auto;padding:20px}}\
.header{{background-color:#16a34a;color:white;padding:20px;text-align:center;border-radius:5px}}\
.content{{background-color:#f9fafb;padding:20px;margin-top:20px;border-radius:5px}}\
.receipt-details{{background-color:white;padding:15px;margin:15px 0;border-radius:5px;border-left:4px solid #16a34a}}\
.amount{{font-size:24px;font-weight:bold;color:#16a34a}}\
.footer{{text-align:center;margin-top:20px;font-size:12px;color:#666}}\
.row{{display:flex;justify-content:space-between;padding:6px 0;border-bottom:1px solid #e5e7eb}}\
.row:last-child{{border-bottom:none}}.label{{color:#6b7280}}.value{{font-weight:500}}\
</style></head><body>\
<div class=\"header\"><h2>&#10003; Payment Received</h2><p>Thank you &#8212; your payment has been recorded.</p></div>\
<div class=\"content\"><p>Dear {},</p><p>We have received your payment. Here is your receipt:</p>\
<div class=\"receipt-details\"><div class=\"amount\">{} {}</div><div style=\"margin-top: 15px;\">\
<div class=\"row\"><span class=\"label\">Invoice Number</span><span class=\"value\">{}</span></div>\
<div class=\"row\"><span class=\"label\">Payment Date</span><span class=\"value\">{}</span></div>\
{method_row}{reference_row}\
<div class=\"row\"><span class=\"label\">Status</span><span class=\"value\" style=\"color: #16a34a;\">Completed</span></div>\
</div></div><p>If you have any questions about this payment, please don't hesitate to contact us.</p>\
<p>Thank you for your business!</p></div>\
<div class=\"footer\"><p>This is an automated payment receipt. Please do not reply to this email.</p></div>\
</body></html>",
        esc_html(name),
        esc_html(&receipt.currency),
        esc_html(&receipt.amount),
        esc_html(&receipt.invoice_number),
        esc_html(&receipt.payment_date),
    );
    (text, html)
}
