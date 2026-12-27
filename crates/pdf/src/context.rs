//! The variable context old designs expect: `invoice.*`, `quote.*`, `settings.*`, `item.*`.

use serde_json::{json, Map, Value};

use crate::model::{BillDoc, BillKind, BillStatus, PaymentQr};

fn status_text(doc: &BillDoc) -> &'static str {
    match doc.status {
        Some(BillStatus::Draft) => "draft",
        Some(BillStatus::Sent) => "sent",
        Some(BillStatus::Paid) => "paid",
        Some(BillStatus::Overdue) => "overdue",
        Some(BillStatus::Cancelled) => "cancelled",
        Some(BillStatus::WrittenOff) => "written off",
        None => match doc.kind {
            BillKind::Quote => "draft",
            _ => "issued",
        },
    }
}

/// True when a printed tax row is the second tax (falls back to position for old callers).
pub(crate) fn tax_is_second(t: &crate::model::TaxLine, index: usize) -> bool {
    match t.kind.as_deref() {
        Some(kind) => kind.eq_ignore_ascii_case("second"),
        None => index == 1,
    }
}

fn line_value(line: &crate::model::BillLine, index: usize) -> Value {
    json!({
        "number": index + 1,
        "description": line.description,
        "quantity": line.quantity,
        "unit_price": line.unit_price,
        "total_amount": line.amount,
        "amount": line.amount,
        "kind": if line.kind.is_empty() { "manual" } else { line.kind.as_str() },
        "is_hours": line.is_hours(),
        "note": line.note,
        "title": line.title.clone().unwrap_or_else(|| line.description.clone()),
        "expense_date": line.date.clone().unwrap_or_default(),
        "category": line.category.clone().unwrap_or_default(),
        "date": line.date,
    })
}

fn item_rows(doc: &BillDoc) -> Vec<Value> {
    doc.lines
        .iter()
        .enumerate()
        .map(|(i, line)| line_value(line, i))
        .collect()
}

fn expense_rows(rows: &[Value]) -> Vec<Value> {
    rows.iter()
        .filter(|r| r.get("kind").and_then(|k| k.as_str()) == Some("expense"))
        .cloned()
        .collect()
}

/// Extract the name, IBAN and BIC from payment details or bank details text.
pub(crate) fn bank_details(doc: &BillDoc) -> (String, String, String) {
    let mut name = doc.seller.name.clone();
    let mut iban = String::new();
    let mut bic = String::new();
    if let Some(PaymentQr::Epc {
        name: n,
        iban: i,
        bic: b,
        ..
    }) = &doc.payment_qr
    {
        if !n.trim().is_empty() {
            name = n.trim().to_string();
        }
        iban = i.trim().to_string();
        bic = b.trim().to_string();
        return (name, iban, bic);
    }
    let text = doc
        .payment_details
        .clone()
        .or_else(|| doc.seller.bank_details.clone())
        .unwrap_or_default();
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(pos) = lower.find("iban") {
            let rest = &line[pos + 4..];
            let val = rest.trim_start_matches([':', ' ', '\t']);
            iban = val.split_whitespace().collect::<Vec<_>>().join("");
        } else if let Some(pos) = lower.find("bic") {
            let rest = &line[pos + 3..];
            let val = rest.trim_start_matches([':', ' ', '\t']);
            bic = val.split_whitespace().next().unwrap_or("").to_string();
        }
    }
    (name, iban, bic)
}

/// Build the template context value shared by design fields and table data sources.
pub(crate) fn build_context(doc: &BillDoc) -> Value {
    let rows = item_rows(doc);
    let expenses = expense_rows(&rows);
    let extra_goods: Vec<Value> = rows
        .iter()
        .filter(|r| r.get("kind").and_then(|k| k.as_str()) == Some("goods"))
        .cloned()
        .collect();

    let tax_lines: Vec<Value> = doc
        .taxes
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let second = tax_is_second(t, i);
            json!({
                "kind": if second { "second" } else { "first" },
                "label": t.label.clone().unwrap_or_else(|| if second { doc.labels.second_tax.clone() } else { doc.labels.tax.clone() }),
                "rate": t.rate,
                "compound": t.compound,
                "taxable": t.taxable.clone().unwrap_or_else(|| doc.subtotal.clone().unwrap_or_default()),
                "amount": t.amount,
            })
        })
        .collect();

    let tax_amount = doc
        .tax_total
        .clone()
        .or_else(|| {
            if doc.taxes.len() == 1 {
                Some(doc.taxes[0].amount.clone())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let second_tax = doc
        .taxes
        .iter()
        .enumerate()
        .find(|(i, t)| tax_is_second(t, *i))
        .map(|(_, t)| t);
    let tax2_amount = second_tax.map(|t| t.amount.clone()).unwrap_or_default();
    let tax_rate = doc
        .taxes
        .iter()
        .enumerate()
        .find(|(i, t)| !tax_is_second(t, *i))
        .or_else(|| doc.taxes.first().map(|t| (0, t)))
        .and_then(|(_, t)| t.rate.clone())
        .unwrap_or_default();
    let tax2_rate = second_tax.and_then(|t| t.rate.clone());
    let has_second_tax = second_tax.is_some();
    let show_hours = doc.lines.iter().any(|l| l.is_hours());
    let discount_amount = doc
        .discount
        .as_ref()
        .map(|d| d.amount.clone())
        .unwrap_or_default();

    let project = doc.project.as_ref().map(|p| {
        json!({
            "id": doc.project_id,
            "name": p.name,
            "code": p.code.clone().unwrap_or_default(),
            "description": p.description.clone().unwrap_or_default(),
            "billing_ref": p.billing_ref.clone().unwrap_or_default(),
        })
    });

    let logo = if doc.logo.is_some() { "logo" } else { "" };
    let (_bank_name, bank_iban, bank_bic) = bank_details(doc);

    let invoice = json!({
        "id": Value::Null,
        "number": doc.number,
        "invoice_number": doc.number,
        "display_number": doc.number,
        "issue_date": doc.issue_date,
        "due_date": doc.due_date,
        "status": status_text(doc),
        "client_id": Value::Null,
        "client_name": doc.buyer.name,
        "client_email": doc.buyer.email,
        "client_address": doc.buyer.address,
        "subtotal": doc.subtotal,
        "tax_rate": tax_rate,
        "tax2_rate": tax2_rate,
        "tax2_compound": second_tax.is_some_and(|t| t.compound),
        "tax_amount": tax_amount,
        "tax2_amount": tax2_amount,
        "total_amount": doc.total,
        "discount_amount": discount_amount,
        "discount_value": discount_amount,
        "discount_percent": "",
        "notes": doc.notes,
        "terms": doc.terms,
        "payment_date": doc.payment_date,
        "payment_method": doc.payment_method,
        "payment_status": doc.payment_status.clone().unwrap_or_else(|| "unpaid".into()),
        "payment_reference": doc.payment_reference,
        "payment_notes": doc.payment_notes,
        "amount_paid": doc.amount_paid.as_ref().map(|p| p.amount.clone()).unwrap_or_else(|| "0.00".into()),
        "outstanding_amount": doc.outstanding.clone().unwrap_or_else(|| doc.total.clone()),
        "created_at": doc.created_at,
        "updated_at": doc.updated_at,
        "items": rows,
        "all_line_items": rows,
        "rows": rows,
        "extra_goods": extra_goods,
        "expenses": expenses,
        "project": project.clone().unwrap_or_else(|| json!({"id": Value::Null, "name": "", "code": "", "description": "", "billing_ref": ""})),
        "client": {
            "name": doc.buyer.name,
            "email": doc.buyer.email,
            "address": doc.buyer.address,
            "vat_id": doc.buyer.vat_number,
            "tax_id": doc.buyer.tax_id,
            "contact_person": doc.buyer.contact_person,
            "phone": doc.buyer.phone,
            "bank_details": doc.buyer.bank_details,
        },
        "tax_lines": tax_lines,
        "tax_rows": tax_lines,
        "has_second_tax": has_second_tax,
        "show_breakdown": !doc.taxes.is_empty() || doc.discount.is_some(),
        "show_hours": show_hours,
        "currency_code": doc.currency,
        "currency": doc.currency,
        "payment_details_text": doc.payment_details,
        "payment_purpose": doc.notes,
        "terms_text": doc.terms,
        "vat_category": "S",
        "buyer_snapshot": {
            "legal_name": doc.buyer.name,
            "address": doc.buyer.address,
            "email": doc.buyer.email,
            "vat_number": doc.buyer.vat_number,
            "registration_number": doc.buyer.registration_number,
            "country": doc.buyer.country,
            "bank_details": doc.buyer.bank_details,
        },
        "reference": doc.reference,
        "reason": doc.reason,
        "kind": match doc.kind { BillKind::Invoice => "invoice", BillKind::Quote => "quote", BillKind::CreditNote => "credit_note" },
    });

    let settings = json!({
        "company_name": doc.seller.name,
        "company_address": doc.seller.address,
        "company_email": doc.seller.email,
        "company_phone": doc.seller.phone,
        "company_website": doc.seller.website,
        "company_tax_id": doc.seller.tax_id.clone().or_else(|| doc.seller.vat_number.clone()),
        "company_vat_number": doc.seller.vat_number,
        "company_registration_number": doc.seller.registration_number,
        "company_bank_info": doc.payment_details.clone().or_else(|| doc.seller.bank_details.clone()),
        "company_iban": bank_iban,
        "company_bic": bank_bic,
        "company_country": doc.seller.country,
        "currency": doc.currency,
        "invoice_terms": doc.terms,
        "logo": logo,
    });

    let mut root = Map::new();
    root.insert("invoice".into(), invoice.clone());
    root.insert("quote".into(), invoice);
    root.insert("settings".into(), settings);
    root.insert(
        "now".into(),
        doc.today.clone().map(Value::String).unwrap_or(Value::Null),
    );
    Value::Object(root)
}
