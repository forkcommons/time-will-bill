//! The page behind a private link. The program writes it itself: the client has no account, and the
//! screens of the program are only for people who signed in.

use twb_core::Dec4;

use crate::view::PublicBill;

/// The style of the page; a file of its own because the program allows no style blocks.
pub const CSS: &str = "\
:root{color-scheme:light dark}\
body{font:16px/1.5 system-ui,sans-serif;margin:0;padding:1rem;background:Canvas;color:CanvasText}\
main{max-width:46rem;margin:0 auto}\
h1{font-size:1.5rem;margin:.25rem 0}\
table{width:100%;border-collapse:collapse;margin:1rem 0}\
th,td{text-align:left;padding:.4rem .25rem;border-bottom:1px solid color-mix(in srgb,CanvasText 20%,transparent);vertical-align:top;overflow-wrap:anywhere}\
.n{text-align:right;white-space:nowrap}\
.due{font-size:1.25rem;font-weight:600}\
.pre{white-space:pre-wrap}\
a.button{display:inline-block;padding:.5rem 1rem;border:1px solid currentColor;border-radius:.4rem;color:inherit;text-decoration:none}";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn status_word(status: &str) -> &str {
    match status {
        "issued" | "sent" => "Open",
        "overdue" => "Overdue",
        "paid" => "Paid",
        "written_off" => "Written off",
        "cancelled" => "Cancelled",
        _ => "Draft",
    }
}

/// `decimals`: of the bill's currency. `token`: as it stands in the address.
pub fn html(bill: &PublicBill, decimals: u32, token: &str) -> String {
    let money = |v: Dec4| v.format(decimals).unwrap_or_else(|_| v.to_string());
    let quantity = |v: Dec4| v.to_string();
    let currency = escape(&bill.currency_code);
    let lines: String = bill
        .lines
        .iter()
        .map(|l| {
            format!(
                "<tr><td>{}</td><td class=n>{}</td><td class=n>{}</td><td class=n>{}</td></tr>",
                escape(&l.description),
                quantity(l.quantity),
                money(l.unit_price),
                money(l.total_amount)
            )
        })
        .collect();
    let mut sums = vec![("Subtotal".to_owned(), bill.subtotal)];
    sums.extend(bill.tax_lines.iter().map(|t| {
        let label = if t.kind == "second" {
            "Second tax"
        } else {
            "Tax"
        };
        (format!("{label} {}%", t.tax_rate), t.tax_amount)
    }));
    sums.push(("Total".to_owned(), bill.total_amount));
    if !bill.amount_paid.is_zero() {
        sums.push(("Paid".to_owned(), bill.amount_paid));
    }
    let sums: String = sums
        .into_iter()
        .map(|(label, value)| {
            format!(
                "<tr><td colspan=3 class=n>{}</td><td class=n>{}</td></tr>",
                escape(&label),
                money(value)
            )
        })
        .collect();
    let block = |title: &str, text: &Option<String>| match text.as_deref() {
        Some(text) if !text.trim().is_empty() => {
            format!("<h2>{title}</h2><p class=pre>{}</p>", escape(text))
        }
        _ => String::new(),
    };
    let number = escape(&bill.number);
    let token = escape(token);
    format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<meta name=robots content=noindex><meta name=referrer content=no-referrer>\
<title>Invoice {number}</title><link rel=stylesheet href=/public/bill.css></head><body><main>\
<p>{company}</p><h1>Invoice {number}</h1><p>{client}<br>Issued {issued} · Due {due} · {status}</p>\
<p class=due>To pay: {outstanding} {currency}</p>\
<p><a class=button href=\"/api/v1/public/bills/{token}/pdf\">Download PDF</a></p>\
<table><thead><tr><th>Description</th><th class=n>Quantity</th><th class=n>Price</th><th class=n>Amount</th></tr></thead>\
<tbody>{lines}</tbody><tfoot>{sums}</tfoot></table>{pay}{notes}{terms}</main></body></html>",
        company = escape(&bill.company_name),
        client = escape(&bill.client_name),
        issued = bill.issue_date,
        due = bill.due_date,
        status = status_word(&bill.status),
        outstanding = money(bill.outstanding),
        pay = block("How to pay", &bill.payment_details),
        notes = block("Notes", &bill.notes),
        terms = block("Terms", &bill.terms),
    )
}
