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
a.button,button.button{display:inline-block;padding:.5rem 1rem;border:1px solid currentColor;border-radius:.4rem;color:inherit;text-decoration:none;background:transparent;font:inherit;cursor:pointer}\
.actions{display:flex;flex-wrap:wrap;gap:.5rem;align-items:center}\
form.pay{margin:0}\
.notice{font-weight:600}";

/// The small script of the page: a Pay button posts the form with the header the program asks
/// for, reads the checkout address and takes the payer to the gateway. A signed-in visitor and a
/// portal client work too; a form forged by another site has no such header.
pub const SCRIPT: &str = r#"(function () {
  var forms = document.querySelectorAll("form.pay");
  for (var i = 0; i < forms.length; i++) {
    forms[i].addEventListener("submit", function (event) {
      event.preventDefault();
      var form = event.currentTarget;
      var button = form.querySelector("button");
      if (button) { button.disabled = true; }
      var body = new URLSearchParams(new FormData(form));
      fetch(form.getAttribute("action"), {
        method: "POST",
        credentials: "same-origin",
        headers: {
          "X-TWB": "1",
          "Accept": "application/json"
        },
        body: body
      }).then(function (reply) {
        return reply.json().then(function (data) {
          return { ok: reply.ok, data: data };
        });
      }).then(function (result) {
        if (result.ok && result.data && result.data.success && result.data.url) {
          window.location.assign(result.data.url);
          return;
        }
        var text = (result.data && (result.data.message || result.data.error))
          || "The payment could not be started. Please try again.";
        showError(form, text);
        if (button) { button.disabled = false; }
      }).catch(function () {
        showError(form, "The payment could not be started. Please try again.");
        if (button) { button.disabled = false; }
      });
    });
  }
  function showError(form, text) {
    var holder = form.parentNode;
    var note = holder.querySelector(".pay-error");
    if (!note) {
      note = document.createElement("p");
      note.className = "pay-error";
      note.setAttribute("role", "alert");
      holder.appendChild(note);
    }
    note.textContent = text;
    note.hidden = false;
  }
})();"#;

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

/// `decimals`: of the bill's currency. `token`: as it stands in the address. `gateways`:
/// `(provider, name)` of each active payment gateway, one Pay button each. `notice`: a plain
/// line above the table, such as the gateway return message.
pub fn html(
    bill: &PublicBill,
    decimals: u32,
    token: &str,
    gateways: &[(String, String)],
    notice: Option<&str>,
) -> String {
    let money = |v: Dec4| v.format(decimals).unwrap_or_else(|_| v.to_string());
    let rate = |v: Dec4| twb_core::rate_text(v, decimals);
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
                rate(l.unit_price),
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
    let overpaid_html = if bill.overpaid_amount > Dec4::ZERO {
        format!(
            "<p class=notice>Paid more than the bill: {} {currency}</p>",
            money(bill.overpaid_amount)
        )
    } else {
        String::new()
    };
    let payable = bill.outstanding > Dec4::ZERO
        && !matches!(
            bill.status.as_str(),
            "paid" | "written_off" | "cancelled" | "draft"
        );
    let notice_html = match notice {
        Some(text) if !text.trim().is_empty() => {
            format!("<p class=notice role=status>{}</p>", escape(text))
        }
        _ => String::new(),
    };
    let pay_buttons: String = if payable {
        gateways
            .iter()
            .map(|(provider, name)| {
                let provider = escape(provider);
                let label = escape(name);
                format!(
                    "<form method=post action=\"/api/v1/public/bills/{token}/pay\" class=pay>\
<input type=hidden name=provider value=\"{provider}\"><button class=button type=submit>Pay with {label}</button></form>"
                )
            })
            .collect()
    } else {
        String::new()
    };
    format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<meta name=robots content=noindex><meta name=referrer content=no-referrer>\
<title>Invoice {number}</title><link rel=stylesheet href=/public/bill.css>\
<script src=/public/bill.js defer></script></head><body><main>\
<p>{company}</p><h1>Invoice {number}</h1><p>{client}<br>Issued {issued} · Due {due} · {status}</p>{notice}\
<p class=due>To pay: {outstanding} {currency}</p>\
{overpaid}\
<p class=actions><a class=button href=\"/api/v1/public/bills/{token}/pdf\">Download PDF</a>{pay_buttons}</p>\
<table><thead><tr><th>Description</th><th class=n>Quantity</th><th class=n>Price</th><th class=n>Amount</th></tr></thead>\
<tbody>{lines}</tbody><tfoot>{sums}</tfoot></table>{pay}{notes}{terms}</main></body></html>",
        company = escape(&bill.company_name),
        notice = notice_html,
        client = escape(&bill.client_name),
        issued = bill.issue_date,
        due = bill.due_date,
        status = status_word(&bill.status),
        outstanding = money(bill.outstanding),
        overpaid = overpaid_html,
        pay = block("How to pay", &bill.payment_details),
        notes = block("Notes", &bill.notes),
        terms = block("Terms", &bill.terms),
    )
}
