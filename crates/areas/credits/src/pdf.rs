//! The PDF of a credit note, with the same words and sums as the old ReportLab page.
//! Old: `app/utils/credit_note_pdf.py`.

use twb_bills::store::Invoice;
use twb_core::serde_json::Value;
use twb_core::{Dec4, Error, Reader, Result};
use twb_pdf::{BillDoc, BillKind, BillLine, BillStatus, Look, Party, TaxLine};

use crate::rules::TaxLineView;
use crate::store::{CreditNote, CreditNoteItem};

fn text_of(snapshot: Option<&str>, key: &str) -> Option<String> {
    snapshot
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.get(key).and_then(Value::as_str).map(str::to_owned))
        .filter(|s| !s.trim().is_empty())
}

fn seller(r: &Reader, inv: &Invoice) -> Party {
    let snap = inv.seller_snapshot.as_deref();
    if let Some(name) = text_of(snap, "legal_name") {
        return Party {
            name,
            address: text_of(snap, "address").unwrap_or_default(),
            vat_number: text_of(snap, "vat_number"),
            registration_number: text_of(snap, "registration_number"),
            email: text_of(snap, "email"),
            phone: text_of(snap, "phone"),
            website: text_of(snap, "website"),
            country: text_of(snap, "country"),
            ..Party::default()
        };
    }
    let s = |key: &str| {
        r.setting::<String>(key)
            .ok()
            .filter(|t| !t.trim().is_empty())
    };
    Party {
        name: s("company_name").unwrap_or_default(),
        address: s("company_address").unwrap_or_default(),
        tax_id: s("company_tax_id"),
        email: s("company_email"),
        phone: s("company_phone"),
        website: s("company_website"),
        bank_details: s("company_bank_info"),
        ..Party::default()
    }
}

fn buyer(inv: &Invoice) -> Party {
    let snap = inv.buyer_snapshot.as_deref();
    if let Some(name) = text_of(snap, "legal_name") {
        return Party {
            name,
            address: text_of(snap, "address").unwrap_or_default(),
            vat_number: text_of(snap, "vat_number"),
            registration_number: text_of(snap, "registration_number"),
            country: text_of(snap, "country"),
            email: text_of(snap, "email"),
            ..Party::default()
        };
    }
    Party {
        name: inv.client_name.clone(),
        address: inv.client_address.clone().unwrap_or_default(),
        email: inv.client_email.clone(),
        ..Party::default()
    }
}

fn money(v: Dec4, d: u32) -> String {
    v.format(d).unwrap_or_else(|_| v.to_string())
}

fn quantity(q: Dec4, d: u32) -> String {
    let two = q.round_to(d.max(2)).ok();
    if two == Some(q) {
        q.format(d.max(2)).unwrap_or_else(|_| q.to_string())
    } else {
        q.to_string()
    }
}

fn date_text(r: &Reader, d: twb_core::Date) -> Result<String> {
    let format: String = r.setting("date_format")?;
    Ok(d.format(twb_bills::lines::date_pattern(&format)))
}

/// Builds the credit note PDF.
pub fn credit_note_pdf(
    r: &Reader,
    note: &CreditNote,
    inv: &Invoice,
    items: &[CreditNoteItem],
    tax_rows: &[TaxLineView],
) -> Result<Vec<u8>> {
    let d = inv.decimals();
    let mut doc = BillDoc::invoice(note.credit_number.clone(), seller(r, inv), buyer(inv));
    doc.kind = BillKind::CreditNote;
    doc.issue_date = match note.issue_date {
        Some(day) => date_text(r, day)?,
        None => String::new(),
    };
    doc.reference = Some(inv.display_number().to_owned());
    doc.reason = note.reason.clone().filter(|t| !t.trim().is_empty());
    doc.currency = note.currency_code.clone();
    doc.status = match note.status.as_str() {
        "draft" => Some(BillStatus::Draft),
        _ => None,
    };
    doc.lines = items
        .iter()
        .map(|item| BillLine {
            description: item.description.clone(),
            quantity: Some(quantity(item.quantity, d)),
            unit_price: Some(twb_core::rate_text(item.unit_price, d)),
            amount: money(item.total_amount, d),
            kind: "manual".into(),
            ..BillLine::default()
        })
        .collect();
    doc.subtotal = Some(money(note.subtotal, d));
    doc.tax_total = Some(money(note.tax_amount, d));
    for row in tax_rows {
        let second = row.kind == "second";
        doc.taxes.push(TaxLine {
            label: second.then(|| doc.labels.second_tax.clone()),
            rate: Some(row.rate.to_string()),
            amount: money(row.amount, d),
            taxable: Some(money(row.taxable, d)),
            compound: row.compound,
            kind: Some(row.kind.clone()),
        });
    }
    doc.total = money(note.total_amount, d);
    doc.notes = note.notes.clone().filter(|t| !t.trim().is_empty());
    let mut look = Look::default();
    if r.setting::<bool>("pdf_credit_line").unwrap_or(false) {
        look.footer_text = Some("Created with Time Will Bill".into());
    }
    twb_pdf::render_bill(&doc, &look).map_err(Error::internal)
}
